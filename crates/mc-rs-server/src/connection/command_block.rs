//! Bedrock 2259 CommandBlockUpdate. Command minecarts have a different target.
use super::{Connection, ProtoReader};
use crate::block::{command_tiles, state, world::BlockWorld};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::commands::blocks::MODES;
use crate::world::block_registry::BLOCKS;
use mc_rs_nbt::NbtTag;

struct Edit {
    pos: [i32; 3],
    mode: usize,
    automatic: bool,
    conditional: bool,
    command: String,
    name: String,
    track: bool,
    delay: i32,
    first: bool,
}

impl Edit {
    fn read(r: &mut ProtoReader) -> Option<Self> {
        if r.read_var_u32().ok()? != 1 {
            return None;
        }
        let pos = [
            r.read_var_i32().ok()?,
            r.read_var_i32().ok()?,
            r.read_var_i32().ok()?,
        ];
        let mode = r.read_var_u32().ok()? as usize;
        MODES.get(mode)?;
        let automatic = !r.read_bool().ok()?;
        let conditional = r.read_bool().ok()?;
        let command = r.read_string().ok()?;
        r.read_string().ok()?;
        let name = r.read_string().ok()?;
        r.read_string().ok()?;
        let track = r.read_bool().ok()?;
        let delay = i32::try_from(r.read_u32_le().ok()?).ok()?;
        let first = r.read_bool().ok()?;
        r.read_bool().ok()?;
        if r.remaining() != 0
            || command.len() > 32767
            || name.len() > 256
            || command.contains(['\n', '\r', '\0'])
        {
            return None;
        }
        Some(Self {
            pos,
            mode,
            automatic,
            conditional,
            command,
            name,
            track,
            delay,
            first,
        })
    }

    fn apply(self, world: &mut BlockWorld) -> Option<()> {
        let pos = self.pos;
        let old = world.get(pos);
        if !MODES.contains(&state::name(old)) {
            return None;
        }
        let id = BLOCKS.get(MODES[self.mode]);
        let id = state::with_int(
            id,
            "facing_direction",
            state::get_int(old, "facing_direction")?,
        )?;
        let id = state::with_bool(id, "conditional_bit", self.conditional)?;
        let mut tile = BlockEntity::new(BlockEntityKind::CommandBlock, pos);
        let mut nbt = command_tiles::initial_nbt(id)?;
        nbt.remove("id");
        nbt.remove("CustomName");
        tile.custom_name = Some(self.name);
        for (key, value) in [
            ("auto", self.automatic),
            ("conditionalMode", self.conditional),
            ("TrackOutput", self.track),
            ("ExecuteOnFirstTick", self.first),
        ] {
            nbt.insert(key.into(), NbtTag::Byte(value.into()));
        }
        nbt.insert("Command".into(), NbtTag::String(self.command));
        nbt.insert("TickDelay".into(), NbtTag::Int(self.delay));
        tile.extra_nbt = nbt;
        if old != id {
            world.set(pos, id);
        }
        world.set_block_entity(tile);
        world.send_block_entity(pos);
        Some(())
    }
}

impl Connection {
    pub(super) fn edit_command_block(&self, reader: &mut ProtoReader) {
        if !self.is_op || self.gamemode != 1 || !self.config.allow_cheats {
            return;
        }
        let Some(edit) = Edit::read(reader) else {
            return;
        };
        let feet = self.feet_position();
        let distance: f32 = (0..3)
            .map(|i| (edit.pos[i] as f32 + 0.5 - feet[i]).powi(2))
            .sum();
        if !distance.is_finite() || distance > 64.0 {
            return;
        }
        let Ok(mut cache) = self.chunk_cache.lock() else {
            return;
        };
        if cache.is_loaded(edit.pos[0], edit.pos[2]) {
            edit.apply(&mut BlockWorld::new(&mut cache));
        }
    }
}
