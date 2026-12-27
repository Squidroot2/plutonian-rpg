//! The named workloads. Tune sizes and spacing here.

/// Spacing of the constant-density crowd: one actor per 16 m².
pub(super) const SPACING_M: f32 = 4.0;
/// The crowd grid starts beyond the arena's props and every pursuer's reach.
const NEARBY_FROM_M: f32 = 12.0;
/// Far enough that nothing the player does reaches the crowd.
const DISTANT_FROM_M: f32 = 40.0;
/// Pursuers start close enough to see the player,
/// and near enough to home to chase wherever the player stands.
const PURSUERS: Cluster = Cluster {
    inner_m: 2.8,
    spacing_m: 1.5,
};
const DENSE: Cluster = Cluster {
    inner_m: 2.5,
    spacing_m: 1.3,
};

/// Actors beside the player on a grid, nearest first,
/// so that more of them reach farther out at the same local density.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cluster {
    pub(super) inner_m: f32,
    pub(super) spacing_m: f32,
}

/// Actors spread outward at one actor per `SPACING_M` squared,
/// plus any that start beside the player.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Crowd {
    /// Civilians who stand where they are.
    pub(super) idle: u16,
    /// Civilians who walk a short repeating route.
    pub(super) walkers: u16,
    /// Enemies too far away to notice the player.
    pub(super) waiting: u16,
    pub(super) from_m: f32,
    /// Enemies that chase the player.
    pub(super) pursuers: u16,
    /// Civilians packed beside the player.
    pub(super) packed: u16,
    pub(super) near: Option<Cluster>,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Scenario {
    Crowd(Crowd),
    /// Walkers in parallel lanes, each with a wall to path around,
    /// so that they all ask for a route on the same tick.
    Lanes {
        walkers: u16,
    },
    /// The shipped campaign with nothing added.
    Normal,
    /// Named but not runnable yet, with why.
    Unavailable(
        #[cfg_attr(
            not(any(feature = "headless", feature = "smoke")),
            expect(dead_code, reason = "only the runners report it")
        )]
        &'static str,
    ),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Workload {
    pub(super) name: &'static str,
    pub(super) scenario: Scenario,
}

const fn idle(name: &'static str, count: u16) -> Workload {
    Workload {
        name,
        scenario: Scenario::Crowd(Crowd {
            idle: count,
            walkers: 0,
            waiting: 0,
            from_m: NEARBY_FROM_M,
            pursuers: 0,
            packed: 0,
            near: None,
        }),
    }
}

const fn pursuers(name: &'static str, count: u16, near: Cluster) -> Workload {
    Workload {
        name,
        scenario: Scenario::Crowd(Crowd {
            idle: 0,
            walkers: 0,
            waiting: 0,
            from_m: NEARBY_FROM_M,
            pursuers: count,
            packed: 0,
            near: Some(near),
        }),
    }
}

/// Two fifths idle civilians and a fifth each of walkers, pursuers and waiting enemies.
pub(super) const fn mixed(name: &'static str, fifth: u16) -> Workload {
    Workload {
        name,
        scenario: Scenario::Crowd(Crowd {
            idle: 2 * fifth,
            walkers: fifth,
            waiting: fifth,
            from_m: NEARBY_FROM_M,
            pursuers: fifth,
            packed: 0,
            near: Some(PURSUERS),
        }),
    }
}

/// Three fifths idle civilians, a fifth walkers and a fifth waiting enemies.
const fn distant(name: &'static str, fifth: u16) -> Workload {
    Workload {
        name,
        scenario: Scenario::Crowd(Crowd {
            idle: 3 * fifth,
            walkers: fifth,
            waiting: fifth,
            from_m: DISTANT_FROM_M,
            pursuers: 0,
            packed: 0,
            near: None,
        }),
    }
}

pub(super) const WORKLOADS: &[Workload] = &[
    Workload {
        name: "normal",
        scenario: Scenario::Normal,
    },
    idle("idle-civilians-25", 25),
    idle("idle-civilians-50", 50),
    idle("idle-civilians-100", 100),
    idle("idle-civilians-200", 200),
    pursuers("pursuers-10", 10, PURSUERS),
    pursuers("pursuers-25", 25, PURSUERS),
    pursuers("pursuers-50", 50, PURSUERS),
    Workload {
        name: "path-requests-30",
        scenario: Scenario::Lanes { walkers: 30 },
    },
    mixed("mixed-25", 5),
    mixed("mixed-50", 10),
    mixed("mixed-100", 20),
    mixed("mixed-200", 40),
    distant("distant-125", 25),
    distant("distant-250", 50),
    distant("distant-500", 100),
    pursuers("dense-pursuers-100", 100, DENSE),
    Workload {
        name: "dense-civilians-100",
        scenario: Scenario::Crowd(Crowd {
            idle: 0,
            walkers: 0,
            waiting: 0,
            from_m: NEARBY_FROM_M,
            pursuers: 0,
            packed: 100,
            near: Some(DENSE),
        }),
    },
    Workload {
        name: "allied-20v20",
        scenario: Scenario::Unavailable("allied faction combat is not implemented yet (#1111)"),
    },
];

#[cfg(any(test, feature = "headless", feature = "smoke"))]
pub(super) fn find(name: &str) -> Option<Workload> {
    WORKLOADS
        .iter()
        .copied()
        .find(|workload| workload.name == name)
}
