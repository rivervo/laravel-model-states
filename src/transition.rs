//! `Transition` and `DefaultTransition`: PHP's transition classes.

use std::any::Any;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;

use laravel::model::{Column, Model, UpdateBuilder};

use crate::error::InvalidConfig;
use crate::state::State;

/// A custom transition: PHP's `Transition` (or `DefaultTransition`) subclass with `handle()`.
///
/// Allow it with [`StateConfig::allow_transition_using`](crate::StateConfig::allow_transition_using).
/// `transition_to` makes it with [`new`](Self::new), checks
/// [`can_transition`](Self::can_transition), then runs [`handle`](Self::handle), which saves the
/// model, usually with [`save_state`].
///
/// ```ignore
/// struct PendingToFailed { column: Column<Payment, PaymentState>, message: String }
///
/// impl Transition for PendingToFailed {
///     type Model = Payment;
///     type State = PaymentState;
///     type Args = String;
///
///     fn new(_: &Payment, column: Column<Payment, PaymentState>, _: PaymentState, message: String) -> Self {
///         Self { column, message }
///     }
///
///     async fn handle(self, payment: &mut Payment) -> laravel::Result<()> {
///         payment.error_message = Some(self.message);
///         save_state(payment, self.column, PaymentState::Failed).await
///     }
/// }
/// ```
pub trait Transition: Send + Sized + 'static {
    /// The model the transition changes.
    type Model: Model;
    /// The state field's states.
    type State: State;
    /// What `transition_to_with` passes after the state: PHP's `...$transitionArgs`. `()` for
    /// none.
    type Args: Send + 'static;

    /// Makes the transition: PHP's constructor.
    fn new(
        model: &Self::Model,
        column: Column<Self::Model, Self::State>,
        new_state: Self::State,
        args: Self::Args,
    ) -> Self;

    /// Whether the transition may run now: PHP's `canTransition()`.
    fn can_transition(&self, _model: &Self::Model) -> bool {
        true
    }

    /// Changes and saves the model: PHP's `handle()`.
    fn handle(self, model: &mut Self::Model) -> impl Future<Output = laravel::Result<()>> + Send;
}

/// Sets the state column and saves the model: what PHP's `DefaultTransition::handle()` does.
///
/// # Errors
///
/// Fails when the update fails.
pub async fn save_state<M: Model, S: State>(model: &mut M, column: Column<M, S>, state: S) -> laravel::Result<()> {
    UpdateBuilder::new(model).set(column, state).await
}

/// The transition used when none is configured: PHP's `DefaultTransition`.
pub struct DefaultTransition<M, S> {
    column: Column<M, S>,
    new_state: S,
    model: PhantomData<fn() -> M>,
}

impl<M: Model, S: State> Transition for DefaultTransition<M, S> {
    type Model = M;
    type State = S;
    type Args = ();

    fn new(_model: &M, column: Column<M, S>, new_state: S, (): ()) -> Self {
        Self {
            column,
            new_state,
            model: PhantomData,
        }
    }

    async fn handle(self, model: &mut M) -> laravel::Result<()> {
        save_state(model, self.column, self.new_state).await
    }
}

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A transition with its type erased.
pub(crate) trait DynTransition<M>: Send {
    fn can(&self, model: &M) -> bool;
    fn run<'a>(self: Box<Self>, model: &'a mut M) -> BoxFuture<'a, laravel::Result<()>>;
}

impl<T: Transition> DynTransition<T::Model> for T {
    fn can(&self, model: &T::Model) -> bool {
        self.can_transition(model)
    }

    fn run<'a>(self: Box<Self>, model: &'a mut T::Model) -> BoxFuture<'a, laravel::Result<()>> {
        Box::pin(self.handle(model))
    }
}

type Make<M, S> = fn(&M, Column<M, S>, S, Box<dyn Any + Send>) -> Result<Box<dyn DynTransition<M>>, InvalidConfig>;

/// How to make a configured custom transition, stored in the config without its model type.
pub(crate) struct Erased<M, S> {
    pub(crate) name: &'static str,
    pub(crate) make: Make<M, S>,
}

impl<M: Model, S: State> Erased<M, S> {
    pub(crate) fn of<T: Transition<Model = M, State = S>>() -> Self {
        Self {
            name: std::any::type_name::<T>(),
            make: |model, column, state, args| {
                let args = args.downcast::<T::Args>().map_err(|_| {
                    InvalidConfig(format!(
                        "The transition `{}` takes `{}` as its arguments",
                        std::any::type_name::<T>(),
                        std::any::type_name::<T::Args>()
                    ))
                })?;
                Ok(Box::new(T::new(model, column, state, *args)))
            },
        }
    }
}

pub(crate) fn default_transition<M: Model, S: State>(
    model: &M,
    column: Column<M, S>,
    state: S,
) -> Box<dyn DynTransition<M>> {
    Box::new(DefaultTransition::new(model, column, state, ()))
}
