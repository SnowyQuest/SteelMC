//! Vanilla `Squid`: the squid itself and what glow squids share with it on top
//! of `AgeableWaterCreature`.

mod component;
mod glow_squid;
mod goals;

use std::f32::consts::{PI, TAU};
use std::f64::consts::TAU as TAU_F64;
use std::sync::Arc;

use glam::DVec3;

use steel_macros::entity_behavior;
use steel_math::{DEGREE_90, RAD_TO_DEG, trig, vector};
use steel_registry::entity_data::ParticleData;
use steel_registry::entity_type::EntityTypeRef;
use steel_registry::particle_type::ParticleTypeRef;
use steel_registry::sound_event::SoundEventRef;
use steel_registry::vanilla_entity_data::SquidEntityData;
use steel_registry::vanilla_mob_effects::LEVITATION;
use steel_registry::{sound_events, vanilla_particle_types};
use steel_utils::entity_events::EntityStatus;
use steel_utils::locks::SyncMutex;

use super::ageable_water_creature;
use crate::entity::EntityTable;
use crate::entity::LivingTable;
use crate::entity::MobTable;
use crate::entity::ageable::{self, Age, Ageable, AgeableProps, AgeableTable, Parts};
use crate::entity::component::{Components as _, Has};
use crate::entity::damage::DamageSource;
use crate::entity::living_entity;
use crate::entity::prelude::*;
use crate::entity::{
    EntityBase, EntityMovementEmission, EntityProps, LivingEntityBase, LivingProps, MobBase,
    MobProps, SharedEntity, SpawnRule, horizontal_distance, next_entity_id,
};
use crate::physics::MoveResult;
use crate::physics::MoverType;
use crate::world::World;
use component::Swimming;
pub use glow_squid::GlowSquidEntity;
use goals::{SquidFleeGoal, SquidRandomMovementGoal};

/// The share of a stroke after which the tentacles push the squid.
const STROKE_PUSH_START: f32 = 0.75;
const STROKE_SPEED_ROLL_CHANCE: i32 = 10;
const WATER_DRAG: f64 = 0.9;

mod ink {
    pub const PARTICLE_COUNT: u32 = 30;
    pub const ADULT_POSITION_SCALE: f32 = 0.3;
    pub const BABY_POSITION_SCALE: f32 = 0.1;
    /// Width of the random horizontal spread of each ink particle's direction.
    pub const DIRECTION_SPREAD: f64 = 0.6;
}

pub trait Squid: Parts + Has<Swimming> {
    fn squirt_sound(&self) -> SoundEventRef {
        &sound_events::ENTITY_SQUID_SQUIRT
    }

    fn ink_particle(&self) -> ParticleTypeRef {
        &vanilla_particle_types::SQUID_INK
    }
}

/// `Squid`'s constructor chain: `Mob`'s constructor registers the squid goals
/// before `AgeableWaterCreature`'s sets its malus.
fn construct(mob_base: &MobBase) {
    register_goals(mob_base);
    ageable_water_creature::construct(mob_base);
}

fn register_goals(mob_base: &MobBase) {
    let goal_selector = mob_base.goal_selector();
    goal_selector.add_goal(0, SquidRandomMovementGoal);
    goal_selector.add_goal(1, SquidFleeGoal::new());
}

/// Reports `false` for damage not caused by a mob, even when it was dealt.
fn hurt<E: Squid>(squid: &E, world: &World, source: &DamageSource, amount: f32) -> bool {
    let hurt = living_entity::hurt(squid, world, source, amount);
    if hurt && squid.living().last_hurt_by_mob().is_some() {
        spawn_ink(squid);
        return true;
    }
    false
}

#[must_use]
const fn entity_props<E: Squid>() -> EntityProps<E, SquidLayer> {
    EntityProps {
        default_gravity: |_| 0.08,
        movement_emission: |_| EntityMovementEmission::Events,
        hurt: hurt::<E>,
        ..ageable_water_creature::entity_props().inherited()
    }
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the table entry fixes the signature"
)]
fn breed_offspring<E: Squid + FromEntityBase>(
    parent: &E,
    world: &Arc<World>,
    _: &Ageable<'_>,
) -> Option<SharedEntity> {
    Some(E::new(
        parent.entity_type(),
        next_entity_id(),
        parent.position(),
        Arc::downgrade(world),
    ))
}

#[must_use]
const fn ageable_props<E: Squid + FromEntityBase>() -> AgeableProps<E, SquidLayer> {
    AgeableProps {
        breed_offspring: breed_offspring::<E>,
        ..ageable_water_creature::ageable_props().inherited()
    }
}

#[must_use]
const fn mob_props<E: Squid>() -> MobProps<E, SquidLayer> {
    MobProps {
        ambient_sound: |_| Some(&sound_events::ENTITY_SQUID_AMBIENT),
        // Squids, unlike other water creatures, can be leashed.
        mob_can_be_leashed: |_| true,
        ..ageable_water_creature::mob_props().inherited()
    }
}

fn ai_step<E: Squid>(squid: &E) -> Option<MoveResult> {
    let movement = ageable::ai_step(squid);
    swim(squid);
    movement
}

#[must_use]
const fn living_props<E: Squid>() -> LivingProps<E, SquidLayer> {
    LivingProps {
        sound_volume: |_| 0.4,
        hurt_sound: |_, _| Some(&sound_events::ENTITY_SQUID_HURT),
        death_sound: |_| Some(&sound_events::ENTITY_SQUID_DEATH),
        ai_step: ai_step::<E>,
        // `Squid.travel` moves without `super`'s physics.
        travel: |squid, _| squid.move_entity(MoverType::SelfMovement, squid.velocity()),
        ..ageable_water_creature::living_props().inherited()
    }
}

/// Rotates `local` from squid-local space into world space.
fn rotate_vector<E: Squid>(squid: &E, local: DVec3) -> DVec3 {
    let x_rot = squid
        .get::<Swimming>()
        .state
        .lock()
        .x_body_rot_o
        .to_radians();
    let y_rot = -squid
        .living()
        .living_rotation_state()
        .y_body_rot_o()
        .to_radians();
    vector::y_rot(vector::x_rot(local, x_rot), y_rot)
}

fn spawn_ink<E: Squid>(squid: &E) {
    let Some(world) = squid.level() else {
        return;
    };
    squid.living().make_sound(Some(squid.squirt_sound()));

    let position = squid.position() + rotate_vector(squid, DVec3::new(0.0, -1.0, 0.0));
    let particle_position = position + DVec3::new(0.0, 0.5, 0.0);
    let particle = ParticleData::simple(squid.ink_particle());
    let position_scale = if squid.living().is_baby() {
        ink::BABY_POSITION_SCALE
    } else {
        ink::ADULT_POSITION_SCALE
    };
    for _ in 0..ink::PARTICLE_COUNT {
        let direction = rotate_vector(
            squid,
            DVec3::new(
                f64::from(rand::random::<f32>()) * ink::DIRECTION_SPREAD
                    - ink::DIRECTION_SPREAD / 2.0,
                -1.0,
                f64::from(rand::random::<f32>()) * ink::DIRECTION_SPREAD
                    - ink::DIRECTION_SPREAD / 2.0,
            ),
        );

        let speed = direction * f64::from(position_scale + rand::random::<f32>() * 2.0);
        world.send_particles(particle.clone(), particle_position, 0, speed, 0.1);
    }
}

fn swim<E: Squid>(squid: &E) {
    let (tentacle_movement, movement_vector, stroke_ended) = {
        let mut swimming = squid.get::<Swimming>().state.lock();
        swimming.x_body_rot_o = swimming.x_body_rot;
        swimming.tentacle_movement += swimming.tentacle_speed;

        let stroke_ended = f64::from(swimming.tentacle_movement) > TAU_F64;
        if stroke_ended {
            swimming.tentacle_movement -= TAU;
            if rand::random_range(0..STROKE_SPEED_ROLL_CHANCE) == 0 {
                swimming.tentacle_speed = Swimming::random_tentacle_speed();
            }
        }

        (
            swimming.tentacle_movement,
            swimming.movement_vector,
            stroke_ended,
        )
    };

    if stroke_ended {
        squid.broadcast_entity_event(EntityStatus::SquidAnimSynch);
    }

    if squid.is_in_water() {
        // VANILLA CLIENT-LOCAL: the tentacle angle and rotate speed.
        if tentacle_movement < PI {
            if tentacle_movement / PI > STROKE_PUSH_START {
                squid.set_velocity(movement_vector);
            }
        } else {
            squid.set_velocity(squid.velocity() * WATER_DRAG);
        }

        let movement = squid.velocity();
        let living = squid.living();
        let y_body_rot = living.y_body_rot();
        let y_body_rot = y_body_rot
            + (-(trig::atan2(movement.x, movement.z) as f32) * RAD_TO_DEG - y_body_rot) * 0.1;
        living.set_y_body_rot(y_body_rot);
        squid.base().set_y_rot(y_body_rot);

        let horizontal = horizontal_distance(movement);
        let mut swimming = squid.get::<Swimming>().state.lock();

        swimming.x_body_rot += (-(trig::atan2(horizontal, movement.y) as f32) * RAD_TO_DEG
            - swimming.x_body_rot)
            * 0.1;
    } else {
        let y = match squid.living().mob_effect(LEVITATION) {
            Some(levitation) => 0.05 * f64::from(levitation.amplifier() + 1),
            None => squid.velocity().y - squid.gravity(),
        };
        squid.set_velocity(DVec3::new(0.0, y * f64::from(squid.air_drag()), 0.0));
        let mut swimming = squid.get::<Swimming>().state.lock();
        swimming.x_body_rot += (-DEGREE_90 - swimming.x_body_rot) * 0.02;
    }
}

/// A squid.
#[entity_behavior(class = "Squid", spawn_rule)]
#[derive(Entity)]
pub struct SquidEntity {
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
    entity_data: SyncMutex<SquidEntityData>,
}

impl FromEntityBase for SquidEntity {
    fn from_base(base: EntityBase, entity_type: EntityTypeRef) -> Self {
        let mut entity_data = SquidEntityData::new();
        let living_base = LivingEntityBase::new(entity_type, &mut entity_data);
        Self {
            base,
            entity_type,
            living_base,
            mob_base: MobBase::new(construct),
            age: Age::new(),
            swimming: Swimming::new(),
            entity_data: SyncMutex::new(entity_data),
        }
    }
}

impl SquidEntity {
    pub(crate) const SPAWN_RULE: SpawnRule = ageable_water_creature::SURFACE_SPAWN_RULE;
}

impl Squid for SquidEntity {}

impl EntityTable for SquidEntity {
    type Layer = SquidLayer;
    const ENTITY: EntityProps<Self> = entity_props();
}

impl AgeableTable for SquidEntity {
    const AGEABLE: AgeableProps<Self> = ageable_props();
}

impl MobTable for SquidEntity {
    const MOB: MobProps<Self> = mob_props();
}

impl LivingTable for SquidEntity {
    const LIVING: LivingProps<Self> = living_props();
}

#[cfg(test)]
mod tests;
