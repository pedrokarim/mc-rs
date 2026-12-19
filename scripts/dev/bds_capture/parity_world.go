package main

import (
	"bytes"
	"encoding/binary"
	"fmt"
	"io"
	"math"
	"os"
	"sort"
	"strings"
	"sync"
)

// Palette des états de blocs de mc-rs (`crates/mc-rs-server/data/canonical_block_states.nbt`), qui sert à
// nommer les runtime IDs reçus des deux serveurs : mc-rs envoie l'indice dans cette palette
// (`blockNetworkIdsAreHashes = false`), BDS le hash réseau de l'état (`block-network-ids-are-hashes=true`,
// FNV-1a 32 bits du NBT little-endian {name, states} aux clés triées, dragonfly
// `server/world/network_block_hash.go`, même calcul que `scripts/dev/bds_palette.py`).
type blockPalette struct {
	states []string          // indice mc-rs → « minecraft:nom[clé=valeur,…] »
	byHash map[uint32]string // hash réseau → même texte
}

// blockState lit un runtime ID : hash chez BDS, indice chez mc-rs. Un identifiant inconnu reste visible tel
// quel, c'est un écart en soi.
func (p *blockPalette) blockState(id uint32, hashes bool) string {
	if id == allAirID {
		return "minecraft:air"
	}
	if hashes {
		if s, ok := p.byHash[id]; ok {
			return s
		}
		return fmt.Sprintf("hash inconnu 0x%08x", id)
	}
	if int(id) < len(p.states) {
		return p.states[id]
	}
	return fmt.Sprintf("indice inconnu %d", id)
}

var (
	paletteOnce sync.Once
	palette     *blockPalette
	paletteErr  error
)

func loadPalette(root string) (*blockPalette, error) {
	paletteOnce.Do(func() {
		palette, paletteErr = readPalette(root + "/crates/mc-rs-server/data/canonical_block_states.nbt")
	})
	return palette, paletteErr
}

func readPalette(path string) (*blockPalette, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	r := &nbtReader{buf: bytes.NewReader(data)}
	p := &blockPalette{byHash: map[uint32]string{}}
	for r.buf.Len() > 0 {
		v, err := r.root()
		if err != nil {
			return nil, fmt.Errorf("%s : état %d : %w", path, len(p.states), err)
		}
		name, _ := v["name"].(string)
		states, _ := v["states"].(map[string]any)
		text := stateText(name, states)
		p.states = append(p.states, text)
		p.byHash[networkBlockHash(name, states)] = text
	}
	return p, nil
}

// stateText écrit un état comme la syntaxe des commandes : `minecraft:nom[clé=valeur,…]`, clés triées.
func stateText(name string, states map[string]any) string {
	if len(states) == 0 {
		return name
	}
	keys := make([]string, 0, len(states))
	for k := range states {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	parts := make([]string, len(keys))
	for i, k := range keys {
		switch v := states[k].(type) {
		case string:
			parts[i] = fmt.Sprintf("%s=%q", k, v)
		case uint8:
			parts[i] = fmt.Sprintf("%s=%d", k, v)
		default:
			parts[i] = fmt.Sprintf("%s=%v", k, v)
		}
	}
	return name + "[" + strings.Join(parts, ",") + "]"
}

// networkBlockHash : dragonfly `networkBlockHash` (octets pour les tags byte, int32 pour les int).
func networkBlockHash(name string, states map[string]any) uint32 {
	if name == "minecraft:unknown" {
		return 0xfffffffe
	}
	var b []byte
	str := func(s string) {
		b = binary.LittleEndian.AppendUint16(b, uint16(len(s)))
		b = append(b, s...)
	}
	b = append(b, 10, 0, 0, 8)
	str("name")
	str(name)
	b = append(b, 10)
	str("states")
	keys := make([]string, 0, len(states))
	for k := range states {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		switch v := states[k].(type) {
		case string:
			b = append(b, 8)
			str(k)
			str(v)
		case uint8:
			b = append(b, 1)
			str(k)
			b = append(b, v)
		case int32:
			b = append(b, 3)
			str(k)
			b = binary.LittleEndian.AppendUint32(b, uint32(v))
		}
	}
	b = append(b, 0, 0)
	h := uint32(2166136261)
	for _, c := range b {
		h ^= uint32(c)
		h *= 16777619
	}
	return h
}

// nbtReader lit le NBT réseau de la palette (longueurs en VarUInt32, int en VarInt32 zigzag). Seuls les types
// présents dans la palette sont gérés.
type nbtReader struct{ buf *bytes.Reader }

func (r *nbtReader) root() (map[string]any, error) {
	t, err := r.buf.ReadByte()
	if err != nil {
		return nil, err
	}
	if t != 10 {
		return nil, fmt.Errorf("racine de type %d, compound attendu", t)
	}
	if _, err := r.str(); err != nil {
		return nil, err
	}
	v, err := r.payload(10)
	if err != nil {
		return nil, err
	}
	return v.(map[string]any), nil
}

func (r *nbtReader) uvarint() (uint64, error) { return binary.ReadUvarint(r.buf) }

func (r *nbtReader) varint() (int64, error) {
	u, err := binary.ReadUvarint(r.buf)
	return int64(u>>1) ^ -int64(u&1), err
}

func (r *nbtReader) str() (string, error) {
	n, err := r.uvarint()
	if err != nil {
		return "", err
	}
	b := make([]byte, n)
	_, err = io.ReadFull(r.buf, b)
	return string(b), err
}

func (r *nbtReader) payload(t byte) (any, error) {
	switch t {
	case 1:
		return r.buf.ReadByte()
	case 2:
		var v int16
		err := binary.Read(r.buf, binary.LittleEndian, &v)
		return v, err
	case 3:
		v, err := r.varint()
		return int32(v), err
	case 4:
		return r.varint()
	case 5:
		var v float32
		err := binary.Read(r.buf, binary.LittleEndian, &v)
		return v, err
	case 6:
		var v float64
		err := binary.Read(r.buf, binary.LittleEndian, &v)
		return v, err
	case 8:
		return r.str()
	case 9:
		et, err := r.buf.ReadByte()
		if err != nil {
			return nil, err
		}
		n, err := r.varint()
		if err != nil {
			return nil, err
		}
		out := make([]any, 0, n)
		for range n {
			v, err := r.payload(et)
			if err != nil {
				return nil, err
			}
			out = append(out, v)
		}
		return out, nil
	case 10:
		m := map[string]any{}
		for {
			ct, err := r.buf.ReadByte()
			if err != nil {
				return nil, err
			}
			if ct == 0 {
				return m, nil
			}
			name, err := r.str()
			if err != nil {
				return nil, err
			}
			if m[name], err = r.payload(ct); err != nil {
				return nil, err
			}
		}
	}
	return nil, fmt.Errorf("type NBT %d non géré", t)
}

// subChunk : 4 096 runtime IDs de la première couche (index (x << 8) | (z << 4) | y), nil = air partout.
type subChunk []uint32

// chunkColumn : sous-chunks indexés par leur hauteur (y >> 4), biomes par section de 16 blocs (y = -64 à 319).
type chunkColumn struct {
	subs   map[int]subChunk
	biomes map[int][]uint32
}

// worldModel : ce que le bot sait du monde, rempli par LevelChunk, SubChunk et UpdateBlock. Les runtime IDs
// sont gardés bruts et nommés à la comparaison (hash ou indice selon le serveur).
type worldModel struct {
	mu sync.Mutex
	// Hauteur de la dimension, en sous-chunks : le plus bas et le nombre (dragonfly `Dimension.Range`,
	// `chunk.New`) : Overworld -64 à 319 (24 à partir de -4), Nether 0 à 127 (8), End 0 à 255 (16).
	minSub, subCount int
	chunks           map[[2]int32]*chunkColumn
	// Blocs changés après la réception de leur chunk (UpdateBlock, couche 0).
	updates map[[3]int32]uint32
	// What the bot holds of each column, as the client would (parity_terrain.go).
	terrain terrainState
}

// allAirID : valeur rendue pour un bloc d'un sous-chunk entièrement vide, qui n'a pas de palette (ni
// hash ni indice à lire).
const allAirID = 0xffffffff

// overworldMinSub : plus bas sous-chunk de l'Overworld (y = -64), seule dimension du banc de charge (load.go).
const overworldMinSub = -4

// newWorldModel : vue vide de la dimension dim (0 Overworld, 1 Nether, 2 End).
func newWorldModel(dim int32) *worldModel {
	w := &worldModel{chunks: map[[2]int32]*chunkColumn{}, updates: map[[3]int32]uint32{}, minSub: overworldMinSub, subCount: 24}
	switch dim {
	case 1:
		w.minSub, w.subCount = 0, 8
	case 2:
		w.minSub, w.subCount = 0, 16
	}
	return w
}

// minY : hauteur du plus bas bloc de la dimension.
func (w *worldModel) minY() int32 { return int32(w.minSub) * 16 }

func (w *worldModel) column(x, z int32) *chunkColumn {
	c := w.chunks[[2]int32{x, z}]
	if c == nil {
		c = &chunkColumn{subs: map[int]subChunk{}, biomes: map[int][]uint32{}}
		w.chunks[[2]int32{x, z}] = c
	}
	return c
}

// block renvoie le runtime ID en (x, y, z) et s'il est connu (sous-chunk reçu).
func (w *worldModel) block(x, y, z int32) (uint32, bool) {
	w.mu.Lock()
	defer w.mu.Unlock()
	if id, ok := w.updates[[3]int32{x, y, z}]; ok {
		return id, true
	}
	c := w.chunks[[2]int32{x >> 4, z >> 4}]
	if c == nil {
		return 0, false
	}
	sub, ok := c.subs[int(y>>4)]
	if !ok {
		return 0, false
	}
	if sub == nil {
		return allAirID, true
	}
	return sub[(x&15)<<8|(z&15)<<4|(y&15)], true
}

func (w *worldModel) biome(x, y, z int32) (uint32, bool) {
	w.mu.Lock()
	defer w.mu.Unlock()
	c := w.chunks[[2]int32{x >> 4, z >> 4}]
	if c == nil {
		return 0, false
	}
	b, ok := c.biomes[int(y>>4)]
	if !ok || len(b) == 0 {
		return 0, false
	}
	if len(b) == 1 {
		return b[0], true
	}
	return b[(x&15)<<8|(z&15)<<4|(y&15)], true
}

// hasColumn : le chunk a-t-il tous ses sous-chunks (de -4 à 19 dans l'Overworld) ?
func (w *worldModel) hasColumn(cx, cz int32) bool {
	w.mu.Lock()
	defer w.mu.Unlock()
	c := w.chunks[[2]int32{cx, cz}]
	if c == nil {
		return false
	}
	for y := w.minSub; y < w.minSub+w.subCount; y++ {
		if _, ok := c.subs[y]; !ok {
			return false
		}
	}
	return true
}

// setBlock : UpdateBlock (couche 0).
func (w *worldModel) setBlock(x, y, z int32, id uint32) {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.updates[[3]int32{x, y, z}] = id
}

// levelChunk lit la charge d'un LevelChunk : `count` sous-chunks à partir du plus bas (0 en mode requête),
// puis les biomes s'il en reste.
func (w *worldModel) levelChunk(cx, cz int32, count int, payload []byte) error {
	buf := bytes.NewBuffer(payload)
	w.mu.Lock()
	defer w.mu.Unlock()
	c := w.column(cx, cz)
	for i := range count {
		index, sub, err := decodeSubChunk(buf, w.minSub+i)
		if err != nil {
			return fmt.Errorf("sous-chunk %d : %w", i, err)
		}
		c.subs[index] = sub
		w.dropUpdates(cx, cz, index)
	}
	if count > 0 {
		for y := w.minSub + count; y < w.minSub+w.subCount; y++ {
			c.subs[y] = nil
			w.dropUpdates(cx, cz, y)
		}
	}
	if buf.Len() == 0 {
		return nil
	}
	var last []uint32
	for i := range w.subCount {
		values, same, err := decodeStorage(buf)
		if err != nil {
			return fmt.Errorf("biomes, section %d : %w", i, err)
		}
		if same {
			values = last
		}
		c.biomes[w.minSub+i] = values
		last = values
	}
	return nil
}

// subChunkEntry : une entrée de SubChunk (mode requête de BDS), à la hauteur absolue y.
func (w *worldModel) subChunkEntry(cx, cy, cz int32, result byte, payload []byte) error {
	w.mu.Lock()
	defer w.mu.Unlock()
	c := w.column(cx, cz)
	w.terrain.answer(cx, cy, cz, result)
	switch result {
	case 1: // SubChunkResultSuccess
		_, sub, err := decodeSubChunk(bytes.NewBuffer(payload), int(cy))
		if err != nil {
			return err
		}
		c.subs[int(cy)] = sub
	case 6: // SubChunkResultSuccessAllAir
		c.subs[int(cy)] = nil
	default:
		return fmt.Errorf("résultat %d", result)
	}
	w.dropUpdates(cx, cz, int(cy))
	return nil
}

// announceColumn : LevelChunk of a column, followed in request mode by the request of all its sub-chunks.
func (w *worldModel) announceColumn(cx, cz int32, requested bool) {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.terrain.announce(cx, cz, requested, w.minSub, w.minSub+w.subCount)
}

// dropUpdates oublie les UpdateBlock d'un sous-chunk qui vient d'être reçu en entier.
func (w *worldModel) dropUpdates(cx, cz int32, sy int) {
	for pos := range w.updates {
		if pos[0]>>4 == cx && pos[2]>>4 == cz && int(pos[1]>>4) == sy {
			delete(w.updates, pos)
		}
	}
}

// decodeSubChunk : version 8 ou 9 (dragonfly `decodeSubChunk`) ; seule la première couche est gardée.
// Une couche d'une seule valeur est développée pour que l'accès reste uniforme.
func decodeSubChunk(buf *bytes.Buffer, defaultIndex int) (int, subChunk, error) {
	ver, err := buf.ReadByte()
	if err != nil {
		return 0, nil, err
	}
	if ver != 8 && ver != 9 {
		return 0, nil, fmt.Errorf("version de sous-chunk %d", ver)
	}
	layers, err := buf.ReadByte()
	if err != nil {
		return 0, nil, err
	}
	index := defaultIndex
	if ver == 9 {
		y, err := buf.ReadByte()
		if err != nil {
			return 0, nil, err
		}
		index = int(int8(y))
	}
	var first subChunk
	for l := range int(layers) {
		values, _, err := decodeStorage(buf)
		if err != nil {
			return 0, nil, fmt.Errorf("couche %d : %w", l, err)
		}
		if l == 0 {
			first = make(subChunk, 4096)
			if len(values) == 1 {
				for i := range first {
					first[i] = values[0]
				}
			} else {
				copy(first, values)
			}
		}
	}
	return index, first, nil
}

// decodeStorage lit un stockage palettisé réseau (dragonfly `decodePalettedStorage`, encodage réseau) et
// renvoie les 4 096 valeurs (une seule si la palette n'a qu'une entrée) ; same = « comme la section
// précédente » (0x7f, biomes).
func decodeStorage(buf *bytes.Buffer) ([]uint32, bool, error) {
	head, err := buf.ReadByte()
	if err != nil {
		return nil, false, err
	}
	bits := int(head >> 1)
	if bits == 0x7f {
		return nil, true, nil
	}
	if bits > 32 {
		return nil, false, fmt.Errorf("taille de palette %d", bits)
	}
	var words []uint32
	perWord := 0
	if bits != 0 {
		perWord = 32 / bits
		n := int(math.Ceil(4096 / float64(perWord)))
		raw := buf.Next(n * 4)
		if len(raw) != n*4 {
			return nil, false, io.ErrUnexpectedEOF
		}
		words = make([]uint32, n)
		for i := range words {
			words[i] = binary.LittleEndian.Uint32(raw[i*4:])
		}
	}
	count := int64(1)
	if bits != 0 {
		if count, err = readVarint32(buf); err != nil {
			return nil, false, err
		}
	}
	pal := make([]uint32, count)
	for i := range pal {
		v, err := readVarint32(buf)
		if err != nil {
			return nil, false, err
		}
		pal[i] = uint32(int32(v))
	}
	if bits == 0 {
		return pal, false, nil
	}
	mask := uint32(1)<<bits - 1
	out := make([]uint32, 4096)
	for i := range out {
		w := words[i/perWord]
		idx := (w >> (uint(i%perWord) * uint(bits))) & mask
		if int(idx) < len(pal) {
			out[i] = pal[idx]
		}
	}
	return out, false, nil
}

func readVarint32(buf *bytes.Buffer) (int64, error) {
	u, err := binary.ReadUvarint(buf)
	return int64(u>>1) ^ -int64(u&1), err
}
