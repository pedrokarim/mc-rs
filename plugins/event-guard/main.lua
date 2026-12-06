-- Exemple d'événements du serveur (register_event), noms de PocketMine-MP sans le suffixe Event.
save_default_config()

local config = load_config() or {}
local welcome = config.welcome or ""
local banned = config.banned_words or {}
local zone = config.protected_zone or {}
local zone_x = zone.x or 0
local zone_z = zone.z or 0
local zone_radius = zone.radius or 0
local keep_inventory = config.keep_inventory == true

local function in_protected_zone(event)
  return zone_radius > 0
    and math.abs(event.x - zone_x) <= zone_radius
    and math.abs(event.z - zone_z) <= zone_radius
end

register_event("PlayerJoin", function(event)
  if welcome ~= "" then
    broadcast((welcome:gsub("{player}", event.player)))
  end
end)

register_event("PlayerQuit", function(event)
  log(event.player .. " est parti : " .. event.reason)
end)

register_event("PlayerChat", function(event)
  local message = string.lower(event.message)
  for _, word in ipairs(banned) do
    if string.find(message, string.lower(word), 1, true) then
      event.cancelled = true
      log("message de " .. event.player .. " refusé")
      return
    end
  end
end)

register_event("BlockBreak", function(event)
  if in_protected_zone(event) then
    event.cancelled = true
  end
end)

register_event("BlockPlace", function(event)
  if in_protected_zone(event) then
    event.cancelled = true
  end
end)

register_event("PlayerDeath", function(event)
  if keep_inventory then
    event.keep_inventory = true
    event.keep_xp = true
  end
end)

register_event("PlayerRespawn", function(event)
  log(event.player .. " réapparaît en " .. event.x .. " " .. event.y .. " " .. event.z)
end)
