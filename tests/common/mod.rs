#![allow(dead_code)]

use laravel::model::{Column, Draft, Hooks, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_model_states::{State, StateConfig, Transition, set_default_state};
use serde::{Deserialize, Serialize};

laravel::db::migrations!(fn migrations = "tests/database/migrations");

pub fn create() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("DATABASE_URL", "sqlite::memory:")])
        .with_migrations(migrations())
        .refresh_database()
        .create()
}

/// The PHP tests' `ModelState`, with the same names in the column: class names, or `$name`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
pub enum ModelState {
    #[serde(rename = "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateA")]
    StateA,
    #[serde(rename = "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateB")]
    StateB,
    #[serde(rename = "C")]
    StateC,
    #[serde(rename = "4")]
    StateD,
    #[serde(rename = "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateE")]
    StateE,
    #[serde(rename = "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\AnotherDirectory\\StateF")]
    StateF,
    #[serde(rename = "G")]
    StateG,
    #[serde(rename = "8")]
    StateH,
}

impl State for ModelState {
    const ALL: &'static [Self] = &[
        Self::StateA,
        Self::StateB,
        Self::StateC,
        Self::StateD,
        Self::StateE,
        Self::StateF,
        Self::StateG,
        Self::StateH,
    ];

    fn config() -> StateConfig<Self> {
        StateConfig::new()
            .allow_transition(Self::StateA, Self::StateB)
            .allow_transition([Self::StateA, Self::StateB], Self::StateC)
            .allow_transition(Self::StateA, Self::StateD)
            .allow_transition(Self::StateA, Self::StateF)
            .default(Self::StateA)
    }
}

/// The PHP tests' `OtherModelState`, with custom transitions.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
pub enum OtherModelState {
    #[serde(rename = "Spatie\\ModelStates\\Tests\\Dummy\\OtherModelStates\\StateX")]
    StateX,
    #[serde(rename = "Spatie\\ModelStates\\Tests\\Dummy\\OtherModelStates\\StateY")]
    StateY,
    #[serde(rename = "Spatie\\ModelStates\\Tests\\Dummy\\OtherModelStates\\StateZ")]
    StateZ,
}

impl State for OtherModelState {
    const ALL: &'static [Self] = &[Self::StateX, Self::StateY, Self::StateZ];

    fn config() -> StateConfig<Self> {
        StateConfig::new()
            .allow_transition_using::<CustomTransition>(Self::StateX, Self::StateY)
            .allow_transition_using::<CustomInvalidTransition>(Self::StateX, Self::StateZ)
    }
}

/// `IgnoreSameStateModelState`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
pub enum IgnoreSameState {
    A,
    B,
}

impl State for IgnoreSameState {
    const ALL: &'static [Self] = &[Self::A, Self::B];

    fn config() -> StateConfig<Self> {
        StateConfig::new()
            .ignore_same_state()
            .allow_transition(Self::A, Self::B)
            .default(Self::A)
    }
}

/// `AllowAllTransitionsState`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
pub enum AllowAll {
    A,
    B,
    C,
}

impl State for AllowAll {
    const ALL: &'static [Self] = &[Self::A, Self::B, Self::C];

    fn config() -> StateConfig<Self> {
        StateConfig::new().default(Self::A).allow_all_transitions()
    }
}

/// `allowAllTransitions()` with no states.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
pub enum NoStates {
    A,
}

impl State for NoStates {
    const ALL: &'static [Self] = &[];

    fn config() -> StateConfig<Self> {
        StateConfig::new().allow_all_transitions()
    }
}

macro_rules! test_model {
    ($name:ident, $state:ty) => {
        #[model(table = "test_models", hooks)]
        pub struct $name {
            pub id: i32,
            #[default]
            pub state: $state,
            pub message: Option<String>,
            pub created_at: Option<Timestamp>,
            pub updated_at: Option<Timestamp>,
        }

        impl Hooks for $name {
            async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
                set_default_state(draft, $name::state);
                Ok(())
            }
        }
    };
}

test_model!(TestModel, ModelState);
test_model!(TestModelWithCustomTransition, OtherModelState);
test_model!(TestModelIgnoresSameState, IgnoreSameState);
test_model!(TestModelAllowAllTransitions, AllowAll);
test_model!(TestModelNoStates, NoStates);

/// `CustomTransition`: saves `StateY` and the message it's given.
pub struct CustomTransition {
    pub message: String,
}

impl Transition for CustomTransition {
    type Model = TestModelWithCustomTransition;
    type State = OtherModelState;
    type Args = String;

    fn new(
        _model: &TestModelWithCustomTransition,
        _column: Column<TestModelWithCustomTransition, OtherModelState>,
        _new_state: OtherModelState,
        message: String,
    ) -> Self {
        Self { message }
    }

    async fn handle(self, model: &mut TestModelWithCustomTransition) -> laravel::Result<()> {
        model
            .update()
            .message(self.message)
            .state(OtherModelState::StateY)
            .await
    }
}

/// `CustomInvalidTransition`: `can_transition` is always `false`.
pub struct CustomInvalidTransition;

impl Transition for CustomInvalidTransition {
    type Model = TestModelWithCustomTransition;
    type State = OtherModelState;
    type Args = ();

    fn new(
        _model: &TestModelWithCustomTransition,
        _column: Column<TestModelWithCustomTransition, OtherModelState>,
        _new_state: OtherModelState,
        (): (),
    ) -> Self {
        Self
    }

    fn can_transition(&self, _model: &TestModelWithCustomTransition) -> bool {
        false
    }

    async fn handle(self, _model: &mut TestModelWithCustomTransition) -> laravel::Result<()> {
        unreachable!("the transition is never allowed")
    }
}
