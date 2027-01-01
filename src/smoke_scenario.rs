/// A scripted desktop run selected at launch with a `--smoke-` flag.
/// Any selection isolates the run from the player's saves and settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmokeScenario {
    Arena,
    World,
    Nemi,
    QuestTracking,
    Drill,
    /// Exercise the shared temporary status lifecycle and HUD.
    Statuses,
    /// Exercise the Music and Effects mix.
    Audio,
    /// Exercise the developer console's skill commands.
    Console,
    /// Walk a real-time multi-phase benchmark across Nivalis and the northern trail.
    Bench,
    /// Benchmark world loading, memory and residency in real time.
    Residency,
    /// Run one actor population workload in real time and time its frames.
    Population,
}

impl SmokeScenario {
    /// Benchmarks measure uncapped frames in real time, with VSync forced off.
    /// Every other scenario advances by a fixed virtual step per frame.
    pub fn is_uncapped(self) -> bool {
        matches!(self, Self::Bench | Self::Residency | Self::Population)
    }

    /// Every run of a benchmark that compares frame times draws the same
    /// number of pixels, so its window cannot be resized.
    pub fn has_fixed_window(self) -> bool {
        matches!(self, Self::Residency | Self::Population)
    }

    /// Whether this scenario captures screenshots when the launch allows them.
    pub fn takes_screenshots(self) -> bool {
        self != Self::Bench
    }
}
