//! `HasStates`: PHP's trait of the same name, the `State` instance methods that need the model,
//! and the `StateChanged` event.

use std::any::Any;
use std::future::Future;

use laravel::db::{Builder, Condition};
use laravel::event::Event;
use laravel::model::{Column, Draft, Model};

use crate::error::{CouldNotPerformTransition, InvalidConfig, TransitionNotAllowed, TransitionNotFound};
use crate::state::{IntoStates, State};
use crate::transition::{DefaultTransition, DynTransition, Erased, Transition, default_transition};

/// A state field changed: PHP's `StateChanged` event, dispatched after the transition's `handle`.
#[derive(Debug, Clone, Event)]
pub struct StateChanged<M: Model, S: State> {
    /// The state before the transition.
    pub initial_state: S,
    /// The state after the transition.
    pub final_state: S,
    /// The transition's type name.
    pub transition: &'static str,
    /// The model after the transition.
    pub model: M,
    /// The state column's name.
    pub field: &'static str,
}

/// The state methods of a model's state columns: PHP's `$model->state->transitionTo(...)` and
/// friends, called as `model.transition_to(Model::state, ...)`. Every model has them.
pub trait HasStates: Model {
    /// Transitions `column` to `to` and saves the model: PHP's `transitionTo($state)`.
    ///
    /// # Errors
    ///
    /// [`CouldNotPerformTransition`] when the transition isn't allowed or `can_transition` says
    /// no, [`InvalidConfig`] when the config is invalid, or the save's error.
    fn transition_to<S: State>(
        &mut self,
        column: Column<Self, S>,
        to: S,
    ) -> impl Future<Output = laravel::Result<()>> + Send {
        transition_to(self, column, to, Box::new(()))
    }

    /// Transitions `column` to `to`, passing `args` to the custom transition: PHP's
    /// `transitionTo($state, ...$transitionArgs)`. `args` must be the transition's
    /// [`Args`](Transition::Args).
    ///
    /// # Errors
    ///
    /// As [`transition_to`](Self::transition_to), and [`InvalidConfig`] when `args` has another
    /// type than the transition takes.
    fn transition_to_with<S: State, A: Any + Send>(
        &mut self,
        column: Column<Self, S>,
        to: S,
        args: A,
    ) -> impl Future<Output = laravel::Result<()>> + Send {
        transition_to(self, column, to, Box::new(args))
    }

    /// Runs `transition` on `column` without checking the config: PHP's `transition($transition)`.
    ///
    /// # Errors
    ///
    /// [`CouldNotPerformTransition`] when `can_transition` says no, or the transition's error.
    fn transition<S: State, T: Transition<Model = Self, State = S>>(
        &mut self,
        column: Column<Self, S>,
        transition: T,
    ) -> impl Future<Output = laravel::Result<()>> + Send {
        run(self, column, Box::new(transition), std::any::type_name::<T>())
    }

    /// Whether `column` may transition to `to` now: PHP's `canTransitionTo($state)`.
    ///
    /// # Errors
    ///
    /// [`InvalidConfig`] when the config is invalid or the transition takes arguments.
    fn can_transition_to<S: State>(&self, column: Column<Self, S>, to: S) -> Result<bool, InvalidConfig> {
        can_transition_to(self, column, to, Box::new(()))
    }

    /// Whether `column` may transition to `to` now, passing `args` to the custom transition: PHP's
    /// `canTransitionTo($state, ...$transitionArgs)`.
    ///
    /// # Errors
    ///
    /// [`InvalidConfig`] when the config is invalid or `args` has another type than the
    /// transition takes.
    fn can_transition_to_with<S: State, A: Any + Send>(
        &self,
        column: Column<Self, S>,
        to: S,
        args: A,
    ) -> Result<bool, InvalidConfig> {
        can_transition_to(self, column, to, Box::new(args))
    }

    /// The states `column` may transition to now, in config order: PHP's
    /// `transitionableStateInstances()` (`transitionableStates()` gives their
    /// [names](State::name)).
    ///
    /// # Errors
    ///
    /// [`InvalidConfig`] when the config is invalid or a transition takes arguments.
    fn transitionable_states<S: State>(&self, column: Column<Self, S>) -> Result<Vec<S>, InvalidConfig> {
        let config = S::config();
        config.validate()?;
        let mut states = Vec::new();
        for state in config.transitionable_states(column.get(self)) {
            if self.can_transition_to(column, state.clone())? {
                states.push(state);
            }
        }
        Ok(states)
    }

    /// How many states `column` may transition to now: PHP's `transitionableStatesCount()`.
    ///
    /// # Errors
    ///
    /// As [`transitionable_states`](Self::transitionable_states).
    fn transitionable_states_count<S: State>(&self, column: Column<Self, S>) -> Result<usize, InvalidConfig> {
        self.transitionable_states(column).map(|states| states.len())
    }

    /// Whether `column` may transition to any state now: PHP's `hasTransitionableStates()`.
    ///
    /// # Errors
    ///
    /// As [`transitionable_states`](Self::transitionable_states).
    fn has_transitionable_states<S: State>(&self, column: Column<Self, S>) -> Result<bool, InvalidConfig> {
        self.transitionable_states(column).map(|states| !states.is_empty())
    }
}

impl<M: Model> HasStates for M {}

/// Gives `column` its default state when a create doesn't set it: what PHP's `HasStates` does on
/// `creating`. Call it from the model's `creating` hook.
pub fn set_default_state<M: Model, S: State>(draft: &mut Draft<M>, column: Column<M, S>) {
    if draft.get(column).is_none()
        && let Some(state) = S::config().default_state()
    {
        draft.set(column, state.clone());
    }
}

/// Rows whose `column` is one of `states`: the condition of PHP's `whereState` scope. Combine it
/// with `|` for `orWhereState`.
pub fn where_state<M, S: State>(column: Column<M, S>, states: impl IntoStates<S>) -> Condition {
    column.is_in(states.into_states())
}

/// Rows whose `column` is none of `states`: the condition of PHP's `whereNotState` scope. Combine
/// it with `|` for `orWhereNotState`.
pub fn where_not_state<M, S: State>(column: Column<M, S>, states: impl IntoStates<S>) -> Condition {
    column.is_not_in(states.into_states())
}

/// PHP's `whereState` and `whereNotState` scopes on a model query.
pub trait StateScopes<M>: Sized {
    /// Rows whose `column` is one of `states`: `whereState`.
    #[must_use]
    fn where_state<S: State>(self, column: Column<M, S>, states: impl IntoStates<S>) -> Self;

    /// Rows whose `column` is none of `states`: `whereNotState`.
    #[must_use]
    fn where_not_state<S: State>(self, column: Column<M, S>, states: impl IntoStates<S>) -> Self;
}

impl<M: Model> StateScopes<M> for Builder<M> {
    fn where_state<S: State>(self, column: Column<M, S>, states: impl IntoStates<S>) -> Self {
        self.filter(where_state(column, states))
    }

    fn where_not_state<S: State>(self, column: Column<M, S>, states: impl IntoStates<S>) -> Self {
        self.filter(where_not_state(column, states))
    }
}

/// The transition from `column`'s state to `to`, and its type name.
type Resolved<M> = (Box<dyn DynTransition<M>>, &'static str);

fn resolve<M: Model, S: State>(
    model: &M,
    column: Column<M, S>,
    to: S,
    args: Box<dyn Any + Send>,
) -> Result<Option<Resolved<M>>, InvalidConfig> {
    let config = S::config();
    config.validate()?;
    let from = column.get(model);
    if !config.is_transition_allowed(from, &to) {
        return Ok(None);
    }
    let custom = config.find(from, &to).and_then(|allowed| allowed.transition.clone());
    let Some(custom) = custom else {
        let name = std::any::type_name::<DefaultTransition<M, S>>();
        return Ok(Some((default_transition(model, column, to), name)));
    };
    let erased = custom.downcast_ref::<Erased<M, S>>().ok_or_else(|| {
        InvalidConfig(format!(
            "A transition of `{}` is configured for another model than `{}`",
            std::any::type_name::<S>(),
            std::any::type_name::<M>()
        ))
    })?;
    Ok(Some(((erased.make)(model, column, to, args)?, erased.name)))
}

async fn transition_to<M: Model, S: State>(
    model: &mut M,
    column: Column<M, S>,
    to: S,
    args: Box<dyn Any + Send>,
) -> laravel::Result<()> {
    let Some((transition, name)) = resolve(model, column, to.clone(), args)? else {
        return Err(CouldNotPerformTransition::from(TransitionNotFound {
            from: column.get(model).name(),
            to: to.name(),
            model: std::any::type_name::<M>(),
        })
        .into());
    };
    run(model, column, transition, name).await
}

fn can_transition_to<M: Model, S: State>(
    model: &M,
    column: Column<M, S>,
    to: S,
    args: Box<dyn Any + Send>,
) -> Result<bool, InvalidConfig> {
    Ok(resolve(model, column, to, args)?.is_some_and(|(transition, _)| transition.can(model)))
}

async fn run<M: Model, S: State>(
    model: &mut M,
    column: Column<M, S>,
    transition: Box<dyn DynTransition<M>>,
    name: &'static str,
) -> laravel::Result<()> {
    if !transition.can(model) {
        return Err(CouldNotPerformTransition::from(TransitionNotAllowed {
            transition: name,
            model: std::any::type_name::<M>(),
        })
        .into());
    }
    let initial_state = column.get(model).clone();
    transition.run(model).await?;
    laravel::event::dispatch(StateChanged {
        initial_state,
        final_state: column.get(model).clone(),
        transition: name,
        model: model.clone(),
        field: column.name(),
    })
    .await
}
