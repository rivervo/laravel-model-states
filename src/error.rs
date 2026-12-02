//! The package's errors: PHP's exceptions.

/// A transition couldn't be performed: PHP's `CouldNotPerformTransition`, with its two cases.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CouldNotPerformTransition {
    /// The transition isn't allowed by the state's config: `TransitionNotFound`.
    #[error(transparent)]
    NotFound(#[from] TransitionNotFound),
    /// The transition's `can_transition` said no: `TransitionNotAllowed`.
    #[error(transparent)]
    NotAllowed(#[from] TransitionNotAllowed),
}

/// No transition from `from` to `to` is allowed: PHP's `TransitionNotFound`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "Transition from `{from}` to `{to}` on model `{model}` was not found, did you forget to register it in `{model}::registerStates()`?"
)]
pub struct TransitionNotFound {
    /// The current state's name.
    pub from: String,
    /// The requested state's name.
    pub to: String,
    /// The model's type name.
    pub model: &'static str,
}

/// The transition's `can_transition` returned `false`: PHP's `TransitionNotAllowed`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("The transition `{transition}` is not allowed on model `{model}` at the moment.")]
pub struct TransitionNotAllowed {
    /// The transition's type name.
    pub transition: &'static str,
    /// The model's type name.
    pub model: &'static str,
}

/// The state config is wrong: PHP's `InvalidConfig`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct InvalidConfig(pub String);

/// A name that isn't one of the base state's states: PHP's `UnknownState`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Unknown state `{state}` for `{base}`")]
pub struct UnknownState {
    /// The name that was given.
    pub state: String,
    /// The base state's type name.
    pub base: &'static str,
}
