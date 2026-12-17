use super::{
    block_policy, condition_timing,
    intention::{
        Intention, IntentionBehavior, IntentionBlock, IntentionBlockScope,
        IntentionBlockTargetAction, IntentionCondition, IntentionConditionRule,
        IntentionConditionTransition, IntentionEnforcementMode,
    },
    repository::{
        IntentionRepository, IntentionSessionRepository, WriteIntentionBehaviorInput,
        WriteIntentionBlockInput, WriteIntentionConditionInput, WriteIntentionInput,
    },
};
use crate::common::time::WeekdayMask;
use block_policy::{BlockPolicySubject, BlockPolicyTarget};
use serde::Serialize;
use sqlx::{Pool, Sqlite};
use std::collections::BTreeSet;

pub async fn require_intention_update_allowed(
    pool: &Pool<Sqlite>,
    intention_id: i64,
    input: &WriteIntentionInput,
) -> Result<(), String> {
    let assessment = assess_intention_edit_policy(pool, intention_id, input)
        .await?
        .ok_or_else(|| format!("Intention {} does not exist", intention_id))?;

    match assessment {
        IntentionEditPolicyAssessment::Available => {}
        // Note: Balanced weakening is deliberate UI friction, not backend enforcement.
        // Strict weakening stays blocked here while the frontend owns the delayed confirmation flow.
        IntentionEditPolicyAssessment::Delayed { .. } => {}
        IntentionEditPolicyAssessment::Blocked { reasons } => {
            return Err(format!(
                "Strict Enforcement blocks weakening this active Intention: {}",
                reasons
                    .iter()
                    .map(IntentionWeakeningReason::message)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }

    return Ok(());
}

pub async fn require_intention_delete_allowed(
    pool: &Pool<Sqlite>,
    intention_id: i64,
) -> Result<(), String> {
    let Some(intention) = get_active_block_intention(pool, intention_id).await? else {
        return Ok(());
    };

    if !is_strict_block_intention(&intention) {
        return Ok(());
    }

    return Err("Strict Enforcement blocks deleting this active Intention".to_string());
}

pub async fn require_intention_stop_allowed(
    pool: &Pool<Sqlite>,
    intention_id: i64,
) -> Result<(), String> {
    let Some(intention) = get_active_block_intention(pool, intention_id).await? else {
        return Ok(());
    };

    if !is_strict_block_intention(&intention) {
        return Ok(());
    }

    return Err("Strict Enforcement blocks ending this Intention early".to_string());
}

pub async fn require_intention_complete_allowed(
    pool: &Pool<Sqlite>,
    intention_id: i64,
    end_condition_id: Option<i64>,
) -> Result<(), String> {
    let Some(intention) = get_active_block_intention(pool, intention_id).await? else {
        return Ok(());
    };

    if !is_strict_block_intention(&intention) {
        return Ok(());
    }

    let Some(end_condition_id) = end_condition_id else {
        return Err("Strict Enforcement requires a manual end condition".to_string());
    };
    if has_manual_end_condition(&intention, end_condition_id) {
        return Ok(());
    }

    return Err(
        "Strict Enforcement can only end through its configured manual end condition".to_string(),
    );
}

async fn get_active_block_intention(
    pool: &Pool<Sqlite>,
    intention_id: i64,
) -> Result<Option<Intention>, String> {
    let intention = IntentionRepository::get_by_id(pool, intention_id)
        .await
        .map_err(|error| error.to_string())?;
    let Some(intention) = intention else {
        return Ok(None);
    };

    let active_session =
        IntentionSessionRepository::get_active_session_by_intention_id(pool, intention_id)
            .await
            .map_err(|error| error.to_string())?;
    if active_session.is_none() {
        return Ok(None);
    }

    let IntentionBehavior::Block(_) = &intention.behavior else {
        return Ok(None);
    };

    return Ok(Some(intention));
}

fn is_strict_block_intention(intention: &Intention) -> bool {
    let IntentionBehavior::Block(block) = &intention.behavior else {
        return false;
    };

    return block.enforcement_mode == IntentionEnforcementMode::Strict;
}

fn has_manual_end_condition(intention: &Intention, condition_id: i64) -> bool {
    return intention.conditions.iter().any(|condition| {
        condition.id == condition_id
            && condition.transition == IntentionConditionTransition::End
            && matches!(&condition.rule, IntentionConditionRule::Manual)
    });
}

// MARK: - Assess Edit

pub async fn assess_intention_edit_policy(
    pool: &Pool<Sqlite>,
    intention_id: i64,
    input: &WriteIntentionInput,
) -> Result<Option<IntentionEditPolicyAssessment>, String> {
    let current = IntentionRepository::get_by_id(pool, intention_id)
        .await
        .map_err(|error| error.to_string())?;
    let Some(current) = current else {
        return Ok(None);
    };

    let active_session =
        IntentionSessionRepository::get_active_session_by_intention_id(pool, intention_id)
            .await
            .map_err(|error| error.to_string())?;
    let active_session_started_at = active_session.as_ref().map(|session| session.started_at);

    return Ok(Some(assess_active_edit_policy(
        &current,
        active_session_started_at,
        input,
    )));
}

fn assess_active_edit_policy(
    current: &Intention,
    active_session_started_at: Option<i64>,
    proposed: &WriteIntentionInput,
) -> IntentionEditPolicyAssessment {
    let Some(active_session_started_at) = active_session_started_at else {
        return IntentionEditPolicyAssessment::Available;
    };

    let IntentionBehavior::Block(current_block) = &current.behavior else {
        return IntentionEditPolicyAssessment::Available;
    };

    let reasons =
        collect_weakening_reasons(current, current_block, active_session_started_at, proposed);
    if reasons.is_empty() {
        return IntentionEditPolicyAssessment::Available;
    }

    return match current_block.enforcement_mode {
        IntentionEnforcementMode::Casual => IntentionEditPolicyAssessment::Available,
        IntentionEnforcementMode::Balanced => IntentionEditPolicyAssessment::Delayed {
            duration_ms: current_block.balanced_delay_ms,
            reasons,
        },
        IntentionEnforcementMode::Strict => IntentionEditPolicyAssessment::Blocked { reasons },
    };
}

fn collect_weakening_reasons(
    current: &Intention,
    current_block: &IntentionBlock,
    active_session_started_at: i64,
    proposed: &WriteIntentionInput,
) -> Vec<IntentionWeakeningReason> {
    let mut reasons = Vec::new();

    if let Some(reason) = active_end_weakening_reason(current, proposed, active_session_started_at)
    {
        reasons.push(reason);
    }

    let WriteIntentionBehaviorInput::Block(proposed_block) = &proposed.behavior;
    if lowers_enforcement(
        current_block.enforcement_mode,
        proposed_block.enforcement_mode,
    ) {
        reasons.push(IntentionWeakeningReason::LowersEnforcement);
    }
    if lowers_balanced_delay(current_block, proposed_block) {
        reasons.push(IntentionWeakeningReason::LowersBalancedDelay);
    }
    if weakens_block(current_block, proposed_block) {
        reasons.push(IntentionWeakeningReason::WeakensBlock);
    }

    return reasons;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum IntentionEditPolicyAssessment {
    Available,
    Delayed {
        #[serde(rename = "durationMs")]
        duration_ms: i64,
        reasons: Vec<IntentionWeakeningReason>,
    },
    Blocked {
        reasons: Vec<IntentionWeakeningReason>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum IntentionWeakeningReason {
    ShortensEnd,
    RemovesAutomaticEnd,
    LowersEnforcement,
    LowersBalancedDelay,
    WeakensBlock,
}

impl IntentionWeakeningReason {
    fn message(&self) -> &'static str {
        return match self {
            Self::ShortensEnd => "shortens the end time",
            Self::RemovesAutomaticEnd => "removes the automatic end",
            Self::LowersEnforcement => "lowers enforcement",
            Self::LowersBalancedDelay => "lowers the Balanced pause",
            Self::WeakensBlock => "weakens the block",
        };
    }
}

// MARK: - Assess End Conditions

fn active_end_weakening_reason(
    current: &Intention,
    proposed: &WriteIntentionInput,
    started_at: i64,
) -> Option<IntentionWeakeningReason> {
    let current_end_at = automatic_intention_end_at(&current.conditions, started_at);
    let proposed_end_at = automatic_write_end_at(&proposed.conditions, started_at);

    return match (current_end_at, proposed_end_at) {
        (Some(current_end_at), Some(proposed_end_at)) if proposed_end_at < current_end_at => {
            // An added schedule can make the earliest end sooner while every existing window
            // still blocks at least as much. That is a stricter intention, not a shorter one.
            if schedule_windows_are_covered(&current.conditions, &proposed.conditions) {
                None
            } else {
                Some(IntentionWeakeningReason::ShortensEnd)
            }
        }
        (Some(_), None) => Some(IntentionWeakeningReason::RemovesAutomaticEnd),
        _ => None,
    };
}

struct ScheduleWindow {
    start_ms: i32,
    end_ms: i32,
    weekdays_mask: Option<WeekdayMask>,
}

fn schedule_windows_are_covered(
    current: &[IntentionCondition],
    proposed: &[WriteIntentionConditionInput],
) -> bool {
    let current_windows = schedule_windows(
        current
            .iter()
            .map(|condition| (&condition.transition, &condition.rule)),
    );
    if current_windows.is_empty() {
        return false;
    }

    let proposed_windows = schedule_windows(
        proposed
            .iter()
            .map(|condition| (&condition.transition, &condition.rule)),
    );
    return current_windows.iter().all(|current_window| {
        proposed_windows
            .iter()
            .any(|proposed_window| proposed_window.covers(current_window))
    });
}

fn schedule_windows<'a, I>(conditions: I) -> Vec<ScheduleWindow>
where
    I: IntoIterator<Item = (&'a IntentionConditionTransition, &'a IntentionConditionRule)>,
{
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for (transition, rule) in conditions {
        let IntentionConditionRule::Schedule(rule) = rule else {
            continue;
        };
        let window_edge = (
            rule.time_of_day_ms.as_millis_since_midnight(),
            rule.weekdays_mask.clone(),
        );
        match transition {
            IntentionConditionTransition::Start => starts.push(window_edge),
            IntentionConditionTransition::End => ends.push(window_edge),
        }
    }

    return starts
        .into_iter()
        .zip(ends)
        .map(|((start_ms, weekdays_mask), (end_ms, _))| ScheduleWindow {
            start_ms,
            end_ms,
            weekdays_mask,
        })
        .collect();
}

impl ScheduleWindow {
    fn covers(&self, other: &ScheduleWindow) -> bool {
        return self.start_ms <= other.start_ms
            && self.end_ms >= other.end_ms
            && weekdays_cover(&self.weekdays_mask, &other.weekdays_mask);
    }
}

fn weekdays_cover(covering: &Option<WeekdayMask>, covered: &Option<WeekdayMask>) -> bool {
    return match (covering, covered) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(covering), Some(covered)) => covered.as_bits() & !covering.as_bits() == 0,
    };
}

fn automatic_intention_end_at(conditions: &[IntentionCondition], started_at: i64) -> Option<i64> {
    return condition_timing::automatic_intention_end_at(conditions, started_at);
}

fn automatic_write_end_at(
    conditions: &[WriteIntentionConditionInput],
    started_at: i64,
) -> Option<i64> {
    return condition_timing::automatic_condition_end_at(
        conditions
            .iter()
            .map(|condition| (&condition.transition, &condition.rule)),
        started_at,
    );
}

// MARK: - Assess Enforcement

fn lowers_enforcement(
    current: IntentionEnforcementMode,
    proposed: IntentionEnforcementMode,
) -> bool {
    return enforcement_rank(proposed) < enforcement_rank(current);
}

fn enforcement_rank(mode: IntentionEnforcementMode) -> u8 {
    return match mode {
        IntentionEnforcementMode::Casual => 0,
        IntentionEnforcementMode::Balanced => 1,
        IntentionEnforcementMode::Strict => 2,
    };
}

fn lowers_balanced_delay(current: &IntentionBlock, proposed: &WriteIntentionBlockInput) -> bool {
    if current.enforcement_mode != IntentionEnforcementMode::Balanced {
        return false;
    }
    if proposed.enforcement_mode != IntentionEnforcementMode::Balanced {
        return false;
    }

    return proposed.balanced_delay_ms < current.balanced_delay_ms;
}

// MARK: - Assess Block Strength

// Note: Weakening means access that is currently blocked would become available
fn weakens_block(current: &IntentionBlock, proposed: &WriteIntentionBlockInput) -> bool {
    return match (current.scope, proposed.scope) {
        (IntentionBlockScope::WholeDevice, IntentionBlockScope::WholeDevice) => false,
        (IntentionBlockScope::WholeDevice, _) => true,
        (_, IntentionBlockScope::WholeDevice) => false,
        (IntentionBlockScope::AllowTargets, IntentionBlockScope::BlockTargets) => true,
        _ => {
            let current_block_targets =
                target_set_from_block(current, IntentionBlockTargetAction::Block);
            let current_allow_targets =
                target_set_from_block(current, IntentionBlockTargetAction::Allow);
            let proposed_block_targets =
                target_set_from_write_block(proposed, IntentionBlockTargetAction::Block);
            let proposed_allow_targets =
                target_set_from_write_block(proposed, IntentionBlockTargetAction::Allow);
            let candidate_targets = current_block_targets
                .iter()
                .chain(current_allow_targets.iter())
                .chain(proposed_block_targets.iter())
                .chain(proposed_allow_targets.iter())
                .collect::<BTreeSet<_>>();
            let candidate_subjects = candidate_subjects_from_targets(candidate_targets);

            candidate_subjects.iter().any(|subject| {
                subject.is_blocked_by(
                    current.scope,
                    &current_block_targets,
                    &current_allow_targets,
                ) && !subject.is_blocked_by(
                    proposed.scope,
                    &proposed_block_targets,
                    &proposed_allow_targets,
                )
            })
        }
    };
}

fn target_set_from_block(
    block: &IntentionBlock,
    action: IntentionBlockTargetAction,
) -> BTreeSet<BlockPolicyTarget> {
    return block
        .app_targets
        .iter()
        .filter(|target| target.action == action)
        .filter_map(|target| target.app.bundle_id.as_deref().map(BlockPolicyTarget::app))
        .chain(
            block
                .website_targets
                .iter()
                .filter(|target| target.action == action)
                .map(|target| {
                    BlockPolicyTarget::website(target.website.hostname.clone(), target.path.clone())
                }),
        )
        .collect();
}

fn target_set_from_write_block(
    block: &WriteIntentionBlockInput,
    action: IntentionBlockTargetAction,
) -> BTreeSet<BlockPolicyTarget> {
    return block
        .app_targets
        .iter()
        .filter(|target| target.action == action)
        .filter_map(|target| target.app.bundle_id.as_deref().map(BlockPolicyTarget::app))
        .chain(
            block
                .website_targets
                .iter()
                .filter(|target| target.action == action)
                .map(|target| {
                    BlockPolicyTarget::website(target.website.hostname.clone(), target.path.clone())
                }),
        )
        .collect();
}

fn candidate_subjects_from_targets(
    targets: BTreeSet<&BlockPolicyTarget>,
) -> Vec<BlockPolicySubject> {
    let apps = targets
        .iter()
        .filter(|target| matches!(target, BlockPolicyTarget::App { .. }))
        .map(|target| (*target).clone())
        .collect::<Vec<_>>();
    let websites = targets
        .iter()
        .filter(|target| matches!(target, BlockPolicyTarget::Website { .. }))
        .map(|target| (*target).clone())
        .collect::<Vec<_>>();

    let mut subjects = targets
        .iter()
        .map(|target| BlockPolicySubject::from_target((*target).clone()))
        .collect::<Vec<_>>();
    // Note: Edit policy cannot know which apps can host website focus, so compare all app/website pairs
    for app in &apps {
        for website in &websites {
            let (
                BlockPolicyTarget::App { bundle_id },
                BlockPolicyTarget::Website { hostname, path },
            ) = (app, website)
            else {
                continue;
            };

            subjects.push(BlockPolicySubject::app_and_website(
                bundle_id.clone(),
                hostname.clone(),
                path.clone(),
            ));
        }
    }

    return subjects;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::{
        catalog::{
            repository::{UpsertAppInput, UpsertWebsiteInput},
            types::{App, Website},
        },
        intentions::{
            intention::{IntentionBlockAppTarget, IntentionBlockWebsiteTarget},
            repository::{
                WriteIntentionBlockAppTargetInput, WriteIntentionBlockWebsiteTargetInput,
            },
        },
    };

    #[test]
    fn adding_a_schedule_block_does_not_shorten_the_end() {
        let started_at = local_noon();
        let current = intention_with_schedules(vec![(hour_ms(9), hour_ms(17))]);
        let proposed = write_intention_with_schedules(vec![
            (hour_ms(9), hour_ms(17)),
            (hour_ms(12), hour_ms(13)),
        ]);

        assert_eq!(
            active_end_weakening_reason(&current, &proposed, started_at),
            None
        );
    }

    #[test]
    fn shortening_a_schedule_end_is_still_weakening() {
        let started_at = local_noon();
        let current = intention_with_schedules(vec![(hour_ms(9), hour_ms(17))]);
        let proposed = write_intention_with_schedules(vec![(hour_ms(9), hour_ms(16))]);

        assert_eq!(
            active_end_weakening_reason(&current, &proposed, started_at),
            Some(IntentionWeakeningReason::ShortensEnd)
        );
    }

    fn local_noon() -> i64 {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        return crate::common::time::local_unix_ms_from_date_and_time(date, &hour_time(12))
            .unwrap();
    }

    fn hour_ms(hour: i32) -> i32 {
        return hour * 60 * 60 * 1000;
    }

    fn hour_time(hour: i32) -> crate::common::time::TimeOnly {
        return crate::common::time::TimeOnly::from_millis_since_midnight(hour_ms(hour)).unwrap();
    }

    fn intention_with_schedules(windows: Vec<(i32, i32)>) -> Intention {
        return Intention {
            id: 1,
            name: "Test".to_string(),
            behavior: crate::modules::intentions::intention::IntentionBehavior::Break,
            conditions: schedule_conditions(windows),
            paused_at: None,
            resumed_at: None,
            updated_at: 0,
            created_at: 0,
        };
    }

    fn write_intention_with_schedules(windows: Vec<(i32, i32)>) -> WriteIntentionInput {
        return WriteIntentionInput {
            name: "Test".to_string(),
            behavior: WriteIntentionBehaviorInput::Block(write_block(
                IntentionBlockScope::BlockTargets,
                Vec::new(),
            )),
            conditions: schedule_conditions(windows)
                .into_iter()
                .map(|condition| WriteIntentionConditionInput {
                    transition: condition.transition,
                    rule: condition.rule,
                })
                .collect(),
        };
    }

    fn schedule_conditions(windows: Vec<(i32, i32)>) -> Vec<IntentionCondition> {
        let mut conditions = Vec::new();
        for (index, (start_ms, end_ms)) in windows.into_iter().enumerate() {
            let id = (index as i64) * 2;
            conditions.push(schedule_condition(
                id + 1,
                IntentionConditionTransition::Start,
                start_ms,
            ));
            conditions.push(schedule_condition(
                id + 2,
                IntentionConditionTransition::End,
                end_ms,
            ));
        }
        return conditions;
    }

    fn schedule_condition(
        id: i64,
        transition: IntentionConditionTransition,
        time_ms: i32,
    ) -> IntentionCondition {
        return IntentionCondition {
            id,
            transition,
            rule: IntentionConditionRule::Schedule(
                crate::modules::intentions::intention::IntentionConditionScheduleRule {
                    time_of_day_ms: crate::common::time::TimeOnly::from_millis_since_midnight(
                        time_ms,
                    )
                    .unwrap(),
                    weekdays_mask: None,
                },
            ),
            updated_at: 0,
            created_at: 0,
        };
    }

    #[test]
    fn adding_allow_exception_weakens_block_target_scope() {
        let current = block(
            IntentionBlockScope::BlockTargets,
            vec![website_target(
                IntentionBlockTargetAction::Block,
                "studio.youtube.com",
            )],
        );
        let proposed = write_block(
            IntentionBlockScope::BlockTargets,
            vec![
                write_website_target(
                    IntentionBlockTargetAction::Block,
                    "studio.youtube.com",
                    None,
                ),
                write_website_target(IntentionBlockTargetAction::Allow, "youtube.com", None),
            ],
        );

        assert!(weakens_block(&current, &proposed));
    }

    #[test]
    fn adding_website_allow_exception_does_not_weaken_app_block() {
        let current = block_with_targets(
            IntentionBlockScope::BlockTargets,
            vec![app_target(
                IntentionBlockTargetAction::Block,
                "com.apple.Safari",
            )],
            vec![],
        );
        let proposed = write_block_with_targets(
            IntentionBlockScope::BlockTargets,
            vec![write_app_target(
                IntentionBlockTargetAction::Block,
                "com.apple.Safari",
            )],
            vec![write_website_target(
                IntentionBlockTargetAction::Allow,
                "example.com",
                None,
            )],
        );

        assert!(!weakens_block(&current, &proposed));
    }

    #[test]
    fn allowing_app_weakens_website_only_allow_target_scope() {
        let current = block(
            IntentionBlockScope::AllowTargets,
            vec![website_target(
                IntentionBlockTargetAction::Allow,
                "example.com",
            )],
        );
        let proposed = write_block_with_targets(
            IntentionBlockScope::AllowTargets,
            vec![write_app_target(
                IntentionBlockTargetAction::Allow,
                "com.apple.Safari",
            )],
            vec![write_website_target(
                IntentionBlockTargetAction::Allow,
                "example.com",
                None,
            )],
        );

        assert!(weakens_block(&current, &proposed));
    }

    #[test]
    fn adding_unrelated_allow_exception_does_not_weaken_block_target_scope() {
        let current = block(
            IntentionBlockScope::BlockTargets,
            vec![website_target(
                IntentionBlockTargetAction::Block,
                "youtube.com",
            )],
        );
        let proposed = write_block(
            IntentionBlockScope::BlockTargets,
            vec![
                write_website_target(IntentionBlockTargetAction::Block, "youtube.com", None),
                write_website_target(IntentionBlockTargetAction::Allow, "google.com", None),
            ],
        );

        assert!(!weakens_block(&current, &proposed));
    }

    #[test]
    fn adding_path_allow_exception_weakens_block_target_scope() {
        let current = block(
            IntentionBlockScope::BlockTargets,
            vec![website_target(
                IntentionBlockTargetAction::Block,
                "youtube.com",
            )],
        );
        let proposed = write_block(
            IntentionBlockScope::BlockTargets,
            vec![
                write_website_target(IntentionBlockTargetAction::Block, "youtube.com", None),
                write_website_target(
                    IntentionBlockTargetAction::Allow,
                    "youtube.com",
                    Some("/watch"),
                ),
            ],
        );

        assert!(weakens_block(&current, &proposed));
    }

    #[test]
    fn broader_allow_target_weakens_when_switching_from_block_to_allow_scope() {
        let current = block(
            IntentionBlockScope::BlockTargets,
            vec![website_target(
                IntentionBlockTargetAction::Block,
                "studio.youtube.com",
            )],
        );
        let proposed = write_block(
            IntentionBlockScope::AllowTargets,
            vec![write_website_target(
                IntentionBlockTargetAction::Allow,
                "youtube.com",
                None,
            )],
        );

        assert!(weakens_block(&current, &proposed));
    }

    #[test]
    fn adding_block_exception_does_not_weaken_allow_target_scope() {
        let current = block(
            IntentionBlockScope::AllowTargets,
            vec![website_target(
                IntentionBlockTargetAction::Allow,
                "youtube.com",
            )],
        );
        let proposed = write_block(
            IntentionBlockScope::AllowTargets,
            vec![
                write_website_target(IntentionBlockTargetAction::Allow, "youtube.com", None),
                write_website_target(
                    IntentionBlockTargetAction::Block,
                    "studio.youtube.com",
                    None,
                ),
            ],
        );

        assert!(!weakens_block(&current, &proposed));
    }

    #[test]
    fn removing_unrelated_block_exception_does_not_weaken_allow_target_scope() {
        let current = block(
            IntentionBlockScope::AllowTargets,
            vec![
                website_target(IntentionBlockTargetAction::Allow, "youtube.com"),
                website_target(IntentionBlockTargetAction::Block, "google.com"),
            ],
        );
        let proposed = write_block(
            IntentionBlockScope::AllowTargets,
            vec![write_website_target(
                IntentionBlockTargetAction::Allow,
                "youtube.com",
                None,
            )],
        );

        assert!(!weakens_block(&current, &proposed));
    }

    #[test]
    fn removing_block_exception_weakens_allow_target_scope() {
        let current = block(
            IntentionBlockScope::AllowTargets,
            vec![
                website_target(IntentionBlockTargetAction::Allow, "studio.youtube.com"),
                website_target(IntentionBlockTargetAction::Block, "youtube.com"),
            ],
        );
        let proposed = write_block(
            IntentionBlockScope::AllowTargets,
            vec![write_website_target(
                IntentionBlockTargetAction::Allow,
                "studio.youtube.com",
                None,
            )],
        );

        assert!(weakens_block(&current, &proposed));
    }

    fn block(
        scope: IntentionBlockScope,
        website_targets: Vec<IntentionBlockWebsiteTarget>,
    ) -> IntentionBlock {
        return block_with_targets(scope, Vec::new(), website_targets);
    }

    fn block_with_targets(
        scope: IntentionBlockScope,
        app_targets: Vec<IntentionBlockAppTarget>,
        website_targets: Vec<IntentionBlockWebsiteTarget>,
    ) -> IntentionBlock {
        return IntentionBlock {
            enforcement_mode: IntentionEnforcementMode::Balanced,
            balanced_delay_ms: 15_000,
            scope,
            app_targets,
            website_targets,
        };
    }

    fn app_target(action: IntentionBlockTargetAction, bundle_id: &str) -> IntentionBlockAppTarget {
        return IntentionBlockAppTarget {
            action,
            app: App {
                id: 1,
                stable_id: bundle_id.to_string(),
                name: None,
                bundle_id: Some(bundle_id.to_string()),
                process_path: None,
                icon: None,
                color: None,
            },
        };
    }

    fn website_target(
        action: IntentionBlockTargetAction,
        hostname: &str,
    ) -> IntentionBlockWebsiteTarget {
        return IntentionBlockWebsiteTarget {
            action,
            website: Website {
                id: 1,
                hostname: hostname.to_string(),
                name: None,
                icon: None,
                color: None,
            },
            path: None,
        };
    }

    fn write_block(
        scope: IntentionBlockScope,
        website_targets: Vec<WriteIntentionBlockWebsiteTargetInput>,
    ) -> WriteIntentionBlockInput {
        return write_block_with_targets(scope, Vec::new(), website_targets);
    }

    fn write_block_with_targets(
        scope: IntentionBlockScope,
        app_targets: Vec<WriteIntentionBlockAppTargetInput>,
        website_targets: Vec<WriteIntentionBlockWebsiteTargetInput>,
    ) -> WriteIntentionBlockInput {
        return WriteIntentionBlockInput {
            enforcement_mode: IntentionEnforcementMode::Balanced,
            balanced_delay_ms: 15_000,
            scope,
            app_targets,
            website_targets,
        };
    }

    fn write_app_target(
        action: IntentionBlockTargetAction,
        bundle_id: &str,
    ) -> WriteIntentionBlockAppTargetInput {
        return WriteIntentionBlockAppTargetInput {
            action,
            app: UpsertAppInput {
                stable_id: bundle_id.to_string(),
                name: None,
                bundle_id: Some(bundle_id.to_string()),
                process_path: None,
                icon: None,
                color: None,
            },
        };
    }

    fn write_website_target(
        action: IntentionBlockTargetAction,
        hostname: &str,
        path: Option<&str>,
    ) -> WriteIntentionBlockWebsiteTargetInput {
        return WriteIntentionBlockWebsiteTargetInput {
            action,
            website: UpsertWebsiteInput {
                hostname: hostname.to_string(),
                name: None,
                icon: None,
                color: None,
            },
            path: path.map(str::to_string),
        };
    }
}
