package main

import (
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// mapInfoRequest demande l'image de la carte tenue (MapInfoRequest), comme le client dès qu'une carte remplie
// est en main : l'identifiant est le `map_uuid` du NBT de l'objet.
func (b *botSession) mapInfoRequest() string {
	held := b.heldItem()
	id, ok := mapUUID(held.Stack.NBTData)
	if !ok {
		return "l'objet tenu n'a pas de map_uuid"
	}
	if err := b.conn.WritePacket(&packet.MapInfoRequest{MapID: id}); err != nil {
		return "MapInfoRequest non envoyé : " + err.Error()
	}
	return ""
}

// mapUUID lit le `map_uuid` d'un NBT d'objet (Long, entier signé).
func mapUUID(nbt map[string]any) (int64, bool) {
	switch v := nbt["map_uuid"].(type) {
	case int64:
		return v, true
	case int32:
		return int64(v), true
	}
	return 0, false
}
