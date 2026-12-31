//! Typed locations in Home and Hidden. Identifiers stay stable when paths move.

use super::*;

macro_rules! locations {
    ($kind:ident, $field:ident, $root:ident, $($variant:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $kind { $($variant),+ }

        impl $kind {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub fn kind(self) -> Kind { LAYOUT.$field[&self].kind }

            /// The word in `[owners]` that keeps it, or `link` for Link's own.
            pub fn owner(self) -> &'static str { &LAYOUT.$field[&self].owner }

            /// The layout's default path relative to this location's root.
            pub fn relative(self) -> &'static str { &LAYOUT.$field[&self].path }

            /// Its stable ID in `layout.toml`, by which the map pins it.
            pub fn id(self) -> String { kebab(&format!("{self:?}")) }

            /// The layout's default under an explicit root, as a fresh
            /// machine has it, without consulting the map.
            pub fn at_default(self, root: &Path) -> PathBuf { root.join(self.relative()) }

            /// This process's location, refusing an unavailable root.
            pub fn try_path(self) -> anyhow::Result<PathBuf> { self.try_at(&Root::$root.try_path()?) }

            /// [`Self::try_at`], for a caller that takes no error. It stops,
            /// with why, where the map can't be read: a person may have moved
            /// it from the layout's default. A program that keeps running
            /// goes on with the last good map ([`super::map::go_on`]).
            pub fn at(self, root: &Path) -> PathBuf {
                self.at_by(root, standing)
                    .unwrap_or_else(|why| panic!("couldn't tell where {} is: {why:#}", self.id()))
            }

            /// [`Self::path`], an error where that would stop: for what must
            /// know its last good place in a program that keeps running.
            pub fn last_path(self) -> anyhow::Result<PathBuf> {
                self.at_by(&Root::$root.last_path()?, standing)
            }

            /// This process's location, as its root's [`Root::path`] answers.
            pub fn path(self) -> PathBuf { self.at(&Root::$root.path()) }
        }
    }
}

/// The map in `hidden` for what takes no error: in a program that keeps
/// running, the last good one where it can't be read.
fn standing(hidden: &Path) -> anyhow::Result<super::map::Map> {
    match crate::try_home_dir() {
        Ok(user_home) => super::map::standing_in(&user_home, hidden),
        Err(_no_home) => super::map::cached(hidden),
    }
}

locations!(
    Home,
    home,
    Home,
    Agents,
    Teams,
    Boxes,
    Drive,
    Archive,
    Safe,
    Marker,
    Settings,
    AgentSettings,
    AgentDefaults,
    TeamSpecs,
    Models,
    SandboxPresets
);

locations!(
    Hidden,
    hidden,
    Hidden,
    Bin,
    Map,
    Settings,
    Installation,
    Maintenance,
    AgentPolicy,
    SecretSettings,
    MigrationJournal,
    StoppedServices,
    Migrations,
    AgentPlaces,
    Agents,
    AgentData,
    AgentMachines,
    AgentEnvironments,
    AgentIds,
    AgentServices,
    GroupIds,
    Context,
    ModelContext,
    Shims,
    Mktemp,
    HarnessConfigured,
    SharedMemory,
    SharedHarnesses,
    TeamMemory,
    Sending,
    Receiving,
    Restoring,
    TeamMoving,
    Moved,
    Moving,
    Held,
    TransferScratch,
    HarnessHistory,
    AgentMove,
    ProgramStaging,
    HarnessGrants,
    Teams,
    Claude,
    Codex,
    OpenclawDoctorRelease,
    ClaudePrograms,
    CodexPrograms,
    DeepseekPrograms,
    OpenclawPrograms,
    HermesPrograms,
    Installations,
    SharedBridges,
    Jobs,
    EnvLogs,
    MeasureLog,
    Boxes,
    BoxMachines,
    Storage,
    Clouds,
    Envs,
    Gcp,
    BundleSigners,
    Bundles,
    Measures,
    ModelFacts,
    ModelPolicy,
    ModuleOffers,
    Approvals,
    Sandboxes,
    SandboxGrants,
    SandboxRuns,
    Secrets,
    Update,
    StoreScratch,
    Prices,
    Aws,
    AgentCredentials,
    MeasureCredentials,
    Releases,
    Artifacts,
    HarnessMeasureLog,
    Logs,
    MeasureData,
    CoreProgram,
    Modules,
    Services,
    Apart,
    ArchiveStaging,
    Upgrades
);

fn kebab(name: &str) -> String {
    let mut out = String::new();
    for (index, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if index > 0 {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

impl Home {
    /// This location in the Link folder `home`, where this machine's map
    /// puts it when `home` is the Link folder the map names, else the
    /// layout's default. An error where the map can't be read.
    pub fn try_at(self, home: &Path) -> anyhow::Result<PathBuf> {
        self.at_by(home, super::map::cached)
    }

    /// [`Self::try_at`], by the map `read` answers for an installation folder.
    fn at_by(
        self,
        home: &Path,
        read: fn(&Path) -> anyhow::Result<super::map::Map>,
    ) -> anyhow::Result<PathBuf> {
        // With no home folder there's no map to name another place.
        let (Ok(user_home), Ok(hidden)) = (crate::try_home_dir(), crate::try_installation_dir())
        else {
            return Ok(self.at_default(home));
        };
        let map = read(&hidden)?;
        Ok(match map.link_folder(&user_home) == home {
            true => resolved(home, map.relative(super::map::Entry::Home(self))),
            false => self.at_default(home),
        })
    }
}

impl Hidden {
    /// This location in installation folder `hidden`, where the map there puts
    /// it, an error where that can't be read. The map itself is at its fixed
    /// path.
    pub fn try_at(self, hidden: &Path) -> anyhow::Result<PathBuf> {
        self.at_by(hidden, super::map::cached)
    }

    /// [`Self::try_at`], by the map `read` answers for `hidden`.
    fn at_by(
        self,
        hidden: &Path,
        read: fn(&Path) -> anyhow::Result<super::map::Map>,
    ) -> anyhow::Result<PathBuf> {
        if self == Hidden::Map {
            return Ok(self.at_default(hidden));
        }
        let map = read(hidden)?;
        let entry = map.relative(super::map::Entry::Hidden(self));
        Ok(resolved(hidden, entry))
    }

    /// A path relative to an explicit user's home, for remote recipes and
    /// traces: the layout's default, as this machine's map is no other's.
    pub fn relative_to_home(self) -> PathBuf {
        self.at_default(Path::new(&LAYOUT.roots.hidden))
    }

    /// State in an explicit isolated home, independent of LNK_INSTALLATION_DIR.
    pub fn in_home(self, home: &Path) -> PathBuf {
        self.at(&home.join(&LAYOUT.roots.hidden))
    }
}

fn resolved(root: &Path, entry: &str) -> PathBuf {
    if Path::new(entry).is_absolute() {
        PathBuf::from(entry)
    } else {
        root.join(entry)
    }
}

impl Runtime {
    /// [`Self::try_at`], whatever the map says.
    fn at_by(
        self,
        root: &Path,
        _: fn(&Path) -> anyhow::Result<super::map::Map>,
    ) -> anyhow::Result<PathBuf> {
        self.try_at(root)
    }

    /// This location under the runtime folder `root`, which no map moves.
    fn try_at(self, root: &Path) -> anyhow::Result<PathBuf> {
        Ok(self.at_default(root))
    }
}

locations!(
    Runtime,
    runtime,
    Runtime,
    AgentNetwork,
    SharedTools,
    ToolServers,
    Bridges,
    Checks,
    Sandbox,
    SandboxTraffic,
    MemorySockets,
    Displays,
    AgentRunning,
    Left,
    Locks
);
