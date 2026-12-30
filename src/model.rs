//! Passive application records. No toolkit, clock reads, or device state.

use crate::config::{PanelConfig, Theme};
use chrono::{DateTime, FixedOffset, NaiveDate};
use sophia_service_client::protocol::{BatteryFacts, NetworkFacts, SystemFacts, VolumeFacts};
use std::collections::BTreeMap;

/// A module slot together with its replacement generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleId {
    /// Index in the configuration's module table.
    pub index: usize,
    /// Configuration incarnation, advanced on replacement.
    pub generation: u64,
}

/// An observed workspace with protocol identity separate from its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    /// Opaque indicator identity.
    pub id: u64,
    /// Authorized output identity.
    pub output: u64,
    /// Display name.
    pub name: String,
    /// Selected on this output.
    pub active: bool,
    /// Visible on another output.
    pub visible: bool,
    /// Requires attention.
    pub urgent: bool,
    /// Available activation action; absent is not activatable.
    pub action: Option<u64>,
}

/// Latest complete indicator observation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceSnapshot {
    /// Connection incarnation.
    pub epoch: u64,
    /// Publication generation within that connection.
    pub generation: u64,
    /// Focused output, including outputs without indicators.
    pub active_output: Option<u64>,
    /// Complete indicator set.
    pub entries: Vec<Workspace>,
}

/// The sound as last observed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// Names this observation's devices in a requested change.
    pub target: u64,
    /// Levels, devices and what may be changed.
    pub facts: VolumeFacts,
}

/// The most that a grant leaves for one popout, in physical pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PopoutRoom {
    /// Physical over logical pixels.
    pub scale: (u32, u32),
    /// Longest width and height.
    pub extent: (u32, u32),
    /// Largest area.
    pub area: u64,
    /// Click targets for the bar and its popout together.
    pub targets: usize,
}

/// Single-owner application state.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// Desired configuration.
    pub config: PanelConfig,
    /// Typed styles.
    pub theme: Theme,
    /// Local module lifetime generation.
    pub generation: u64,
    /// Output this panel represents, provided by the driver or fixture.
    pub output: u64,
    /// Current connection; zero means no authorized source.
    pub epoch: u64,
    /// Latest indicator snapshot.
    pub workspaces: WorkspaceSnapshot,
    /// Explicitly observed wall-clock value; never read inside update/view.
    pub time: DateTime<FixedOffset>,
    /// Current host figures; `None` whenever Sophia has none to show.
    pub system: Option<SystemFacts>,
    /// The host's battery, under the same rule.
    pub battery: Option<BatteryFacts>,
    /// The host's main network connection, under the same rule.
    pub network: Option<NetworkFacts>,
    /// The host's sound, under the same rule.
    pub volume: Option<Volume>,
    /// Local calendar/popout intent; this is not native visibility.
    pub popout: Option<ModuleId>,
    /// What a popout may take up; `None` leaves that to Session's answer.
    pub popout_room: Option<PopoutRoom>,
    /// Calendar month, always its first day.
    pub month: NaiveDate,
    /// Explicit fixture presentation strings, keyed by configured identity.
    pub fixture_values: BTreeMap<String, String>,
    /// Marks the source of the preview; never treated as live observations.
    pub fixture: bool,
}
impl Model {
    /// Create an unconnected model with an explicit time observation.
    pub fn new(
        config: PanelConfig,
        theme: Theme,
        output: u64,
        time: DateTime<FixedOffset>,
    ) -> Self {
        use chrono::Datelike;
        let month = time.date_naive().with_day(1).expect("first day exists");
        Self {
            config,
            theme,
            output,
            time,
            month,
            generation: 1,
            epoch: 0,
            workspaces: WorkspaceSnapshot::default(),
            system: None,
            battery: None,
            network: None,
            volume: None,
            popout: None,
            popout_room: None,
            fixture_values: BTreeMap::new(),
            fixture: false,
        }
    }
    /// Identity of a currently configured module.
    pub fn module_id(&self, index: usize) -> ModuleId {
        ModuleId {
            index,
            generation: self.generation,
        }
    }
    /// Validate an asynchronous or retained owner.
    pub fn owns(&self, id: ModuleId) -> bool {
        id.generation == self.generation && id.index < self.config.modules.len()
    }
}
