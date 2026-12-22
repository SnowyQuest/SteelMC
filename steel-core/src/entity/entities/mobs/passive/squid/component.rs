//! Swimming state shared by squids.

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;

use steel_utils::locks::SyncMutex;
use steel_utils::{DowncastType, DowncastTypeKey};

use crate::entity::Entity;
use crate::entity::component::Component;

const MOVEMENT_THRESHOLD_SQR: f64 = 1.0e-5_f32 as f64;

pub(super) struct SwimmingState {
    pub(super) x_body_rot: f32,
    pub(super) x_body_rot_o: f32,
    pub(super) movement_vector: DVec3,
    pub(super) tentacle_speed: f32,
    pub(super) tentacle_movement: f32,
}

/// The swimming state of a vanilla `Squid`.
pub struct Swimming {
    pub(super) state: SyncMutex<SwimmingState>,
}

impl Swimming {
    #[must_use]
    pub(super) fn new() -> Self {
        Self {
            state: SyncMutex::new(SwimmingState {
                x_body_rot: 0.0,
                x_body_rot_o: 0.0,
                movement_vector: DVec3::ZERO,
                tentacle_speed: Self::random_tentacle_speed(),
                tentacle_movement: 0.0,
            }),
        }
    }

    pub(super) fn random_tentacle_speed() -> f32 {
        1.0 / (rand::random::<f32>() + 1.0) * 0.2
    }

    pub(super) fn has_movement_vector(&self) -> bool {
        self.state.lock().movement_vector.length_squared() > MOVEMENT_THRESHOLD_SQR
    }

    pub(super) fn set_movement_vector(&self, movement_vector: DVec3) {
        self.state.lock().movement_vector = movement_vector;
    }
}

// SAFETY: This key is owned by Steel and uniquely identifies `Swimming`.
unsafe impl DowncastType for Swimming {
    const TYPE_KEY: DowncastTypeKey = DowncastTypeKey::new("steel:entity_component/squid_swimming");
}

/// Vanilla does not persist a squid's swimming state.
impl Component for Swimming {
    fn save(&self, _owner: &dyn Entity, _nbt: &mut NbtCompound) {}

    fn load(&self, _owner: &dyn Entity, _nbt: BorrowedNbtCompoundView<'_, '_>) {}
}
