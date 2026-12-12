package main

import (
	"bytes"
	"crypto/aes"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"fmt"
	"net"
	"time"
)

// Découverte LAN NetherNet (port UDP 7551), d'après go-nethernet `discovery` : le client envoie une demande,
// chaque serveur répond avec ses données (nom, monde, joueurs). Depuis 1.26.70, BDS n'annonce plus son nombre de
// joueurs par le ping RakNet mais par cette réponse. Paquet : HMAC-SHA256 du clair, puis le clair chiffré en
// AES-256-ECB (bourrage PKCS#7) ; clé = SHA-256 de 0xdeadbeef en u64 little-endian. Clair : longueur totale
// (u16), identifiant du paquet (u16), identifiant réseau de l'émetteur (u64), 8 octets nuls, corps.

const lanDiscoveryPort = 7551

// mcrsLanPort : port de découverte de mc-rs au banc. BDS, lancé en même temps, tient 7551 ; le port de mc-rs
// suit le sien (19145 → 19149), sous ceux de BDS (19150 à 19152).
func mcrsLanPort(port int) int { return port + 4 }

var lanKey = sha256.Sum256(binary.LittleEndian.AppendUint64(nil, 0xdeadbeef))

// lanServerData : `ServerData` de go-nethernet (version 4 du format).
type lanServerData struct {
	Version               byte
	ServerName            string
	Protocol              int32
	GameVersion           string
	LevelName             string
	PlayerCount           int32
	MaxPlayerCount        int32
	GameType              int32
	EditorWorld           bool
	Hardcore              bool
	AcceptsOnlineAuth     bool
	AcceptsSelfSignedAuth bool
	Nonce                 string
	ConnectionType        int32
	SenderID              uint64
}

func lanEncode(id uint16, sender uint64, body []byte) []byte {
	var plain []byte
	plain = binary.LittleEndian.AppendUint16(plain, uint16(2+2+8+8+len(body)))
	plain = binary.LittleEndian.AppendUint16(plain, id)
	plain = binary.LittleEndian.AppendUint64(plain, sender)
	plain = append(plain, make([]byte, 8)...)
	plain = append(plain, body...)
	pad := aes.BlockSize - len(plain)%aes.BlockSize
	padded := append(append([]byte(nil), plain...), bytes.Repeat([]byte{byte(pad)}, pad)...)
	block, _ := aes.NewCipher(lanKey[:])
	out := make([]byte, len(padded))
	for i := 0; i < len(padded); i += aes.BlockSize {
		block.Encrypt(out[i:], padded[i:i+aes.BlockSize])
	}
	mac := hmac.New(sha256.New, lanKey[:])
	mac.Write(plain)
	return append(mac.Sum(nil), out...)
}

// lanDecode rend l'identifiant du paquet, l'émetteur et le corps.
func lanDecode(b []byte) (uint16, uint64, []byte, error) {
	if len(b) < 32+aes.BlockSize || (len(b)-32)%aes.BlockSize != 0 {
		return 0, 0, nil, fmt.Errorf("longueur %d", len(b))
	}
	block, _ := aes.NewCipher(lanKey[:])
	plain := make([]byte, len(b)-32)
	for i := 0; i < len(plain); i += aes.BlockSize {
		block.Decrypt(plain[i:], b[32+i:32+i+aes.BlockSize])
	}
	pad := int(plain[len(plain)-1])
	if pad == 0 || pad > aes.BlockSize {
		return 0, 0, nil, fmt.Errorf("bourrage %d", pad)
	}
	plain = plain[:len(plain)-pad]
	mac := hmac.New(sha256.New, lanKey[:])
	mac.Write(plain)
	if !hmac.Equal(mac.Sum(nil), b[:32]) {
		return 0, 0, nil, fmt.Errorf("HMAC faux")
	}
	if len(plain) < 20 {
		return 0, 0, nil, fmt.Errorf("en-tête court")
	}
	return binary.LittleEndian.Uint16(plain[2:]), binary.LittleEndian.Uint64(plain[4:]), plain[20:], nil
}

func lanReadVaruint(r *bytes.Reader) uint32 {
	var v uint32
	for i := uint(0); i < 35; i += 7 {
		b, err := r.ReadByte()
		if err != nil {
			return v
		}
		v |= uint32(b&0x7f) << i
		if b&0x80 == 0 {
			break
		}
	}
	return v
}

func lanReadVarint(r *bytes.Reader) int32 {
	u := lanReadVaruint(r)
	v := int32(u >> 1)
	if u&1 != 0 {
		v = ^v
	}
	return v
}

func lanReadString(r *bytes.Reader) string {
	b := make([]byte, lanReadVaruint(r))
	r.Read(b)
	return string(b)
}

func lanReadBool(r *bytes.Reader) bool {
	b, _ := r.ReadByte()
	return b != 0
}

// lanParseResponse lit le corps d'une réponse : longueur u32 (ignorée par le jeu), puis ServerData en hexadécimal.
func lanParseResponse(body []byte) (lanServerData, error) {
	var d lanServerData
	if len(body) < 4 {
		return d, fmt.Errorf("corps court")
	}
	raw, err := hex.DecodeString(string(body[4:]))
	if err != nil {
		return d, err
	}
	r := bytes.NewReader(raw)
	d.Version, _ = r.ReadByte()
	d.ServerName = lanReadString(r)
	d.Protocol = lanReadVarint(r)
	d.GameVersion = lanReadString(r)
	d.LevelName = lanReadString(r)
	d.PlayerCount = lanReadVarint(r)
	d.MaxPlayerCount = lanReadVarint(r)
	d.GameType = lanReadVarint(r)
	d.EditorWorld = lanReadBool(r)
	d.Hardcore = lanReadBool(r)
	d.AcceptsOnlineAuth = lanReadBool(r)
	d.AcceptsSelfSignedAuth = lanReadBool(r)
	d.Nonce = lanReadString(r)
	d.ConnectionType = lanReadVarint(r)
	if r.Len() != 0 {
		return d, fmt.Errorf("%d octet(s) restant(s)", r.Len())
	}
	return d, nil
}

// lanDiscover envoie une demande de découverte à addr (hôte:port) et rend la première réponse.
func lanDiscover(addr string) (lanServerData, error) {
	conn, err := net.Dial("udp", addr)
	if err != nil {
		return lanServerData{}, err
	}
	defer conn.Close()
	var id [8]byte
	rand.Read(id[:])
	req := lanEncode(0, binary.LittleEndian.Uint64(id[:]), nil)
	buf := make([]byte, 2048)
	var last error = fmt.Errorf("sans réponse")
	for attempt := 0; attempt < 5; attempt++ {
		conn.Write(req)
		conn.SetReadDeadline(time.Now().Add(time.Second))
		n, err := conn.Read(buf)
		if err != nil {
			last = err
			continue
		}
		pid, sender, body, err := lanDecode(buf[:n])
		if err != nil || pid != 1 {
			last = fmt.Errorf("paquet %d : %v", pid, err)
			continue
		}
		d, err := lanParseResponse(body)
		d.SenderID = sender
		return d, err
	}
	return lanServerData{}, last
}
