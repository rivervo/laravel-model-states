//! `State` and `StateConfig`: PHP's abstract `State` class and its config.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use laravel::db::{Decode, IntoExpr};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{InvalidConfig, UnknownState};
use crate::transition::{Erased, Transition};

/// A state field's states: PHP's abstract base state class, with one variant per concrete state
/// class.
///
/// Derive `laravel::Enum` so the column stores each state's Serde name. To keep the values the PHP
/// package wrote, rename each variant to its PHP `$name`, or to its class name when it has none:
///
/// ```ignore
/// #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, laravel::Enum)]
/// pub enum PaymentState {
///     #[serde(rename = "pending")]
///     Pending,
///     #[serde(rename = "App\\States\\Paid")]
///     Paid,
/// }
///
/// impl State for PaymentState {
///     const ALL: &'static [Self] = &[Self::Pending, Self::Paid];
///
///     fn config() -> StateConfig<Self> {
///         StateConfig::new().default(Self::Pending).allow_transition(Self::Pending, Self::Paid)
///     }
/// }
/// ```
pub trait State:
    Clone + PartialEq + fmt::Debug + Serialize + DeserializeOwned + IntoExpr + Decode + Send + Sync + 'static
{
    /// Every state: what PHP finds in the base class's directory and `registerState`.
    const ALL: &'static [Self];

    /// The states' config: PHP's `config()`.
    fn config() -> StateConfig<Self>;

    /// The name the column stores: PHP's `getMorphClass()` and `getValue()`.
    fn name(&self) -> String {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::String(name)) => name,
            other => panic!("a state serializes as a string, `{self:?}` gave {other:?}"),
        }
    }

    /// The state named `name`: PHP's `make()` and `resolveStateClass()`.
    ///
    /// # Errors
    ///
    /// [`UnknownState`] when no state has the name.
    fn from_name(name: &str) -> Result<Self, UnknownState> {
        serde_json::from_value(serde_json::Value::String(name.to_owned())).map_err(|_| UnknownState {
            state: name.to_owned(),
            base: std::any::type_name::<Self>(),
        })
    }

    /// Every state's name: the keys of PHP's `getStateMapping()`.
    fn names() -> Vec<String> {
        Self::ALL.iter().map(Self::name).collect()
    }

    /// Whether the state is one of `others`: PHP's `equals(...$otherStates)`.
    fn equals(&self, others: impl IntoStates<Self>) -> bool {
        others.into_states().iter().any(|other| other == self)
    }
}

/// One state or several: what PHP accepts as a state class or an array of them.
pub trait IntoStates<S> {
    /// The states.
    fn into_states(self) -> Vec<S>;
}

impl<S: State> IntoStates<S> for S {
    fn into_states(self) -> Vec<S> {
        vec![self]
    }
}

impl<S: State, const N: usize> IntoStates<S> for [S; N] {
    fn into_states(self) -> Vec<S> {
        self.into()
    }
}

impl<S: State> IntoStates<S> for Vec<S> {
    fn into_states(self) -> Vec<S> {
        self
    }
}

impl<S: State> IntoStates<S> for &[S] {
    fn into_states(self) -> Vec<S> {
        self.to_vec()
    }
}

/// An allowed transition: the custom transition it uses, if any.
#[derive(Clone)]
pub(crate) struct Allowed {
    pub(crate) transition: Option<Arc<dyn Any + Send + Sync>>,
}

/// The default state and allowed transitions of a state field: PHP's `StateConfig`.
#[derive(Clone)]
pub struct StateConfig<S: State> {
    default: Option<S>,
    allowed: Vec<(S, S, Allowed)>,
    ignore_same_state: bool,
    error: Option<InvalidConfig>,
}

impl<S: State> fmt::Debug for StateConfig<S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StateConfig")
            .field("default", &self.default)
            .field(
                "allowed",
                &self.allowed.iter().map(|(from, to, _)| (from, to)).collect::<Vec<_>>(),
            )
            .field("ignore_same_state", &self.ignore_same_state)
            .finish_non_exhaustive()
    }
}

impl<S: State> Default for StateConfig<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: State> StateConfig<S> {
    /// An empty config.
    #[must_use]
    pub fn new() -> Self {
        Self {
            default: None,
            allowed: Vec::new(),
            ignore_same_state: false,
            error: None,
        }
    }

    /// The state new models get: PHP's `default()`.
    #[must_use]
    pub fn default(mut self, state: S) -> Self {
        self.default = Some(state);
        self
    }

    /// Allows a transition to the current state, which then saves nothing new: PHP's
    /// `ignoreSameState()`.
    #[must_use]
    pub fn ignore_same_state(mut self) -> Self {
        self.ignore_same_state = true;
        self
    }

    /// Allows the transition from `from` (one state or several) to `to`, made by the default
    /// transition: PHP's `allowTransition($from, $to)`.
    #[must_use]
    pub fn allow_transition(self, from: impl IntoStates<S>, to: S) -> Self {
        self.allow(from, to, None)
    }

    /// Allows the transition from `from` (one state or several) to `to`, made by the custom
    /// transition `T`: PHP's `allowTransition($from, $to, CustomTransition::class)`.
    #[must_use]
    pub fn allow_transition_using<T: Transition<State = S>>(self, from: impl IntoStates<S>, to: S) -> Self {
        self.allow(from, to, Some(Arc::new(Erased::<T::Model, S>::of::<T>())))
    }

    /// Allows each `(from, to)` pair: PHP's `allowTransitions()`.
    #[must_use]
    pub fn allow_transitions(self, transitions: impl IntoIterator<Item = (S, S)>) -> Self {
        transitions
            .into_iter()
            .fold(self, |config, (from, to)| config.allow_transition(from, to))
    }

    /// Allows every transition between the [states](State::ALL), the same state included: PHP's
    /// `allowAllTransitions()`.
    #[must_use]
    pub fn allow_all_transitions(mut self) -> Self {
        if S::ALL.is_empty() {
            self.error = Some(InvalidConfig(format!(
                "No states registered for {}",
                std::any::type_name::<S>()
            )));
            return self;
        }
        for from in S::ALL {
            for to in S::ALL {
                self = self.allow_transition(from.clone(), to.clone());
            }
        }
        self
    }

    fn allow(mut self, from: impl IntoStates<S>, to: S, transition: Option<Arc<dyn Any + Send + Sync>>) -> Self {
        for from in from.into_states() {
            let allowed = Allowed {
                transition: transition.clone(),
            };
            // A PHP array key: a later entry replaces an earlier one in its place.
            match self.allowed.iter_mut().find(|(f, t, _)| *f == from && *t == to) {
                Some(entry) => entry.2 = allowed,
                None => self.allowed.push((from, to.clone(), allowed)),
            }
        }
        self
    }

    /// The default state: PHP's `$defaultStateClass`.
    #[must_use]
    pub fn default_state(&self) -> Option<&S> {
        self.default.as_ref()
    }

    /// Whether the transition from `from` to `to` is allowed: PHP's `isTransitionAllowed()`.
    #[must_use]
    pub fn is_transition_allowed(&self, from: &S, to: &S) -> bool {
        (self.ignore_same_state && from == to) || self.find(from, to).is_some()
    }

    /// The states that `from` may transition to, in the order they were allowed: PHP's
    /// `transitionableStates()`.
    #[must_use]
    pub fn transitionable_states(&self, from: &S) -> Vec<S> {
        self.allowed
            .iter()
            .filter(|(f, _, _)| f == from)
            .map(|(_, to, _)| to.clone())
            .collect()
    }

    pub(crate) fn find(&self, from: &S, to: &S) -> Option<&Allowed> {
        self.allowed
            .iter()
            .find(|(f, t, _)| f == from && t == to)
            .map(|(_, _, allowed)| allowed)
    }

    /// Fails when the config is invalid, such as `allow_all_transitions` without states.
    ///
    /// # Errors
    ///
    /// The [`InvalidConfig`].
    pub fn validate(&self) -> Result<(), InvalidConfig> {
        self.error.clone().map_or(Ok(()), Err)
    }
}
