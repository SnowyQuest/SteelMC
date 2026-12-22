//! Vanilla `GlowSquid`: a `Squid` that lives in dark water and stops glowing
//! for a while when a mob hurts it.

use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;

use steel_macros::entity_behavior;
use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::particle_type::ParticleTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::GlowSquidEntityData;
use steel_registry::{sound_events, vanilla_blocks, vanilla_particle_types};
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;

use super::Squid;
use super::component::Swimming;
use crate::entity::EntityTable;
use crate::entity::LivingTable;
use crate::entity::MobTable;
use crate::entity::ageable::{Age, AgeableProps, AgeableTable};
use crate::entity::damage::DamageSource;
use crate::entity::prelude::*;
use crate::entity::{
    EntityBase, EntityProps, LivingEntityBase, LivingProps, MobBase, MobProps, SpawnRule,
};
use crate::physics::MoveResult;
use crate::world::{LevelReader, World};

/// Ticks a glow squid stays dark after a mob hurts it.
const DARK_TICKS_WHEN_HURT: i32 = 100;
/// How far below sea level glow squids start to spawn.
const SPAWN_DEPTH: i32 = 33;

/// A glow squid.
#[entity_behavior(class = "GlowSquid", spawn_rule)]
#[derive(Entity)]
#[entity(save = Self::save_dark_ticks, load = Self::load_dark_ticks)]
pub struct GlowSquidEntity {
    base: EntityBase,
    entity_type: EntityTypeRef,
    #[entity(component)]
    living_base: LivingEntityBase,
    #[entity(component)]
    mob_base: MobBase,
    #[entity(component)]
    age: Age,
    #[entity(component)]
    swimming: Swimming,
    entity_data: SyncMutex<GlowSquidEntityData>,
}

impl FromEntityBase for GlowSquidEntity {
    fn from_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let mut entity_data = GlowSquidEntityData::new();
        let living_base = LivingEntityBase::new(entity_type, &mut entity_data);
        Self {
            base,
            entity_type,
            living_base,
            mob_base: MobBase::new(super::construct),
            age: Age::new(),
            swimming: Swimming::new(),
            entity_data: SyncMutex::new(entity_data),
        }
    }
}

impl Squid for GlowSquidEntity {
    fn squirt_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_GLOW_SQUID_SQUIRT
    }

    fn ink_particle(&self) -> ParticleTypeRef {
        &vanilla_particle_types::GLOW_SQUID_INK
    }
}

impl GlowSquidEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = |_, level, _, pos, _| {
        pos.y() <= LevelReader::sea_level(level) - SPAWN_DEPTH
            && level.raw_brightness(pos, 0) == 0
            && level.get_block_state(pos).get_block() == &vanilla_blocks::WATER
    };

    /// Ticks until the glow squid glows again.
    #[must_use]
    pub fn dark_ticks_remaining(&self) -> i32 {
        *self.entity_data.lock().dark_ticks_remaining.get()
    }

    fn set_dark_ticks(&self, ticks: i32) {
        self.entity_data.lock().dark_ticks_remaining.set(ticks);
    }

    fn entity_hurt(&self, world: &World, source: &DamageSource, amount: f32) -> bool {
        let hurt = super::hurt(self, world, source, amount);
        if hurt {
            self.set_dark_ticks(DARK_TICKS_WHEN_HURT);
        }
        hurt
    }

    fn living_ai_step(&self) -> Option<MoveResult> {
        let movement = super::ai_step(self);
        let dark_ticks = self.dark_ticks_remaining();
        if dark_ticks > 0 {
            self.set_dark_ticks(dark_ticks - 1);
        }
        // VANILLA CLIENT-LOCAL: the glow particle.
        movement
    }

    fn save_dark_ticks(&self, nbt: &mut NbtCompound) {
        nbt.insert("DarkTicksRemaining", self.dark_ticks_remaining());
    }

    fn load_dark_ticks(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.set_dark_ticks(nbt.int_value("DarkTicksRemaining").unwrap_or(0));
    }
}

impl EntityTable for GlowSquidEntity {
    type Layer = SquidLayer;
    const ENTITY: EntityProps<Self> = EntityProps {
        hurt: Self::entity_hurt,
        ..super::entity_props()
    };
}

impl AgeableTable for GlowSquidEntity {
    const AGEABLE: AgeableProps<Self> = super::ageable_props();
}

impl MobTable for GlowSquidEntity {
    const MOB: MobProps<Self> = MobProps {
        ambient_sound: |_| Some(&sound_events::ENTITY_GLOW_SQUID_AMBIENT),
        ..super::mob_props()
    };
}

impl LivingTable for GlowSquidEntity {
    const LIVING: LivingProps<Self> = LivingProps {
        hurt_sound: |_, _| Some(&sound_events::ENTITY_GLOW_SQUID_HURT),
        death_sound: |_| Some(&sound_events::ENTITY_GLOW_SQUID_DEATH),
        ai_step: Self::living_ai_step,
        ..super::living_props()
    };
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::DVec3;

    use steel_registry::{init_vanilla_registry, vanilla_damage_types, vanilla_entities};

    use super::*;
    use crate::entity::{SharedEntity, next_entity_id};
    use crate::test_support::fresh_loaded_test_world;

    #[test]
    fn only_damage_by_a_mob_darkens_a_glow_squid() {
        init_vanilla_registry();
        let world_fixture = fresh_loaded_test_world("glow_squid_darkening");
        let world = &world_fixture.world;
        let spawn = |x| {
            let glow_squid = GlowSquidEntity::new(
                &vanilla_entities::GLOW_SQUID,
                next_entity_id(),
                DVec3::new(x, 65.0, 8.0),
                Arc::downgrade(world),
            );
            world
                .try_add_entity(Arc::clone(&glow_squid) as SharedEntity)
                .expect("test glow squid should attach to the loaded chunk");
            glow_squid
        };
        let drown = DamageSource::environment(&vanilla_damage_types::DROWN);

        let drowning = spawn(6.0);
        let health = drowning.living().health();
        assert!(!drowning.hurt(world, &drown, 1.0));
        assert!(drowning.living().health() < health);
        assert_eq!(drowning.dark_ticks_remaining(), 0);

        let attacked = spawn(10.0);
        attacked
            .living()
            .set_last_hurt_by_mob(Some(&(Arc::clone(&drowning) as SharedEntity)));
        assert!(attacked.hurt(world, &drown, 1.0));
        assert_eq!(attacked.dark_ticks_remaining(), DARK_TICKS_WHEN_HURT);
    }
}
