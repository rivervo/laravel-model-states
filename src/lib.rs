//! State machines for your Laravel Rust models: a port of
//! [spatie/laravel-model-states](https://github.com/spatie/laravel-model-states).
//!
//! A state field is a `laravel::Enum` that implements [`State`]; its [`StateConfig`] sets the
//! default state and the allowed transitions, and [`HasStates`] transitions a model's state
//! column. See the [README](https://github.com/rivervo/laravel-model-states) for the guide.

mod error;
mod has_states;
mod state;
mod transition;

pub use crate::error::{
    CouldNotPerformTransition, InvalidConfig, TransitionNotAllowed, TransitionNotFound, UnknownState,
};
pub use crate::has_states::{HasStates, StateChanged, StateScopes, set_default_state, where_not_state, where_state};
pub use crate::state::{IntoStates, State, StateConfig};
pub use crate::transition::{DefaultTransition, Transition, save_state};
