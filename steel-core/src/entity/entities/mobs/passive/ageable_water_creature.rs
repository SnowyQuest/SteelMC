//! Vanilla `AgeableWaterCreature`: ageable mobs that live in water and drown
//! on land.

use steel_registry::blocks::block_state_ext::BlockStateExt as _;
use steel_registry::fluid::FluidStateExt as _;
use steel_registry::{vanilla_blocks, vanilla_damage_types};

use crate::entity::ageable::{self, AgeableProps, Parts};
use crate::entity::ai::path::PathType;
use crate::entity::damage::DamageSource;
use crate::entity::mob;
use crate::entity::prelude::*;
use crate::entity::{EntityProps, LivingProps, MobBase, MobProps, SpawnRule};
use crate::world::LevelReader;

const MAX_AIR_SUPPLY: i32 = 300;
const DROWNING_DAMAGE: f32 = 2.0;
const AMBIENT_SOUND_INTERVAL_TICKS: i32 = 120;
const MAX_BASE_EXPERIENCE_REWARD: i32 = 3;
/// How far below sea level surface water creatures still spawn.
const SURFACE_SPAWN_DEPTH: i32 = 13;

pub fn construct(mob_base: &MobBase) {
    mob_base
        .pathfinding_malus()
        .lock()
        .set(PathType::Water, 0.0);
}

pub fn base_tick<E: Parts>(creature: &E) {
    let air_supply = creature.air_supply();
    mob::base_tick(creature);
    handle_air_supply(creature, air_supply);
}

fn handle_air_supply<E: Parts>(creature: &E, pre_tick_air_supply: i32) {
    if !creature.is_alive() || creature.is_in_water() {
        creature.set_air_supply(MAX_AIR_SUPPLY);
        return;
    }

    creature.set_air_supply(pre_tick_air_supply - 1);
    if creature.living().should_take_drowning_damage() {
        creature.set_air_supply(0);
        if let Some(world) = creature.level() {
            let drown = DamageSource::environment(&vanilla_damage_types::DROWN);
            creature.hurt(&world, &drown, DROWNING_DAMAGE);
        }
    }
}

#[must_use]
pub const fn entity_props<E: Parts>() -> EntityProps<E, AgeableWaterCreatureLayer> {
    EntityProps {
        is_pushed_by_fluid: |_| false,
        base_tick: base_tick::<E>,
        ..ageable::entity_props().inherited()
    }
}

// TODO: `AgeableWaterCreature.checkSpawnObstruction` (`isUnobstructed`)
// once `Mob.checkSpawnObstruction` is a mob property.
#[must_use]
pub const fn mob_props<E: Parts>() -> MobProps<E, AgeableWaterCreatureLayer> {
    MobProps {
        ambient_sound_interval: |_| AMBIENT_SOUND_INTERVAL_TICKS,
        mob_can_be_leashed: |_| false,
        ..ageable::mob_props().inherited()
    }
}

pub fn base_experience_reward<E: Parts>(_: &E) -> i32 {
    1 + rand::random_range(0..MAX_BASE_EXPERIENCE_REWARD)
}

#[must_use]
pub const fn living_props<E: Parts>() -> LivingProps<E, AgeableWaterCreatureLayer> {
    LivingProps {
        base_experience_reward: base_experience_reward::<E>,
        ..ageable::living_props().inherited()
    }
}

#[must_use]
pub const fn ageable_props<E: Parts>() -> AgeableProps<E, AgeableWaterCreatureLayer> {
    AgeableProps::new().inherited()
}

pub(crate) const SURFACE_SPAWN_RULE: SpawnRule = |_, level, _, pos, _| {
    let sea_level = LevelReader::sea_level(level);
    (sea_level - SURFACE_SPAWN_DEPTH..=sea_level).contains(&pos.y())
        && level
            .get_block_state(pos.below())
            .get_fluid_state()
            .is_water()
        && level.get_block_state(pos.above()).get_block() == &vanilla_blocks::WATER
};
