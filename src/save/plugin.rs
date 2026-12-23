use super::*;

pub(crate) const SAVE_NOTICE_DURATION_SECONDS: f32 = 2.0;

#[derive(Resource, Default)]
pub(crate) struct SaveNotice {
    pub(crate) text: Option<&'static str>,
    pub(super) remaining: f32,
}

impl SaveNotice {
    pub(crate) fn sleep_blocked(&mut self) {
        self.text = Some("You cannot sleep during combat.");
        self.remaining = SAVE_NOTICE_DURATION_SECONDS;
    }
}

fn age_notice(time: Res<Time>, mut notice: ResMut<SaveNotice>) {
    if notice.text.is_some() {
        notice.remaining -= time.delta_secs();
        if notice.remaining <= 0.0 {
            notice.text = None;
        }
    }
}

pub(crate) struct SavePlugin {
    pub(crate) smoke: bool,
    pub(crate) directory: Option<PathBuf>,
}

pub(super) fn select_save_directory(
    smoke: Option<PathBuf>,
    override_directory: Option<PathBuf>,
    default: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    smoke.or(override_directory).or_else(default)
}

fn playing_or_sleeping(state: Res<State<GameState>>) -> bool {
    matches!(state.get(), GameState::Playing | GameState::Sleeping)
}

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        let smoke_directory = self
            .smoke
            .then(|| std::env::temp_dir().join(format!("plutonian-smoke-{}", unique_suffix())));
        let path = select_save_directory(smoke_directory, self.directory.clone(), data_path);
        if !self.smoke
            && self.directory.is_some()
            && let Some(path) = &path
        {
            info!("Save directory: {}", path.display());
        }
        app.insert_resource(SaveSlot::new(path))
            .init_resource::<CollectedPickups>()
            .init_resource::<LiveAreaRecords>()
            .init_resource::<RunSave>()
            .init_resource::<RespawnClock>()
            .add_message::<SaveAtBed>()
            .add_message::<RenewArea>()
            .add_message::<SleepWithoutSaving>()
            .init_resource::<SaveNotice>()
            .add_systems(OnEnter(GameState::Loading), reset_session)
            .add_systems(
                OnTransition {
                    exited: GameState::Loading,
                    entered: GameState::Playing,
                },
                restore_actors,
            )
            .add_systems(
                Update,
                (
                    crate::content::clear_sleep_mask,
                    record_disposable_deaths,
                    age_notice,
                    request_game_over,
                )
                    .chain()
                    .after(InteractionSystems)
                    .after(CombatSystems::Resolve)
                    .after(ExperienceUpdates)
                    .after(nemi::react_to_player_hit)
                    .after(guard::react_to_player_hit)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                save_at_bed
                    .in_set(BedSaveSet)
                    .after(CombatSystems::Engagement)
                    .after(InteractionSystems)
                    .after(CombatSystems::Resolve)
                    .after(ExperienceUpdates)
                    .after(nemi::react_to_player_hit)
                    .after(guard::react_to_player_hit)
                    .after(request_game_over)
                    .after(crate::ui::sleep::SleepFadeSet)
                    .run_if(playing_or_sleeping),
            )
            .add_systems(
                Update,
                sleep_without_saving
                    .in_set(SleepEffectsSet)
                    .after(CombatSystems::Engagement)
                    .after(crate::ui::sleep::SleepFadeSet)
                    .run_if(in_state(GameState::Sleeping)),
            )
            .add_systems(
                Update,
                (
                    crate::content::renew_encounters,
                    crate::inventory::renew_pickups,
                )
                    .after(BedSaveSet)
                    .after(SleepEffectsSet)
                    .run_if(playing_or_sleeping),
            );
    }
}
