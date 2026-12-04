# Model States for Laravel Rust

`laravel-model-states` is a port of [spatie/laravel-model-states](https://github.com/spatie/laravel-model-states) to [Laravel Rust](https://crates.io/crates/laravel-rust). It adds state machines to your models: each state field has a fixed set of states, a default state, and the transitions allowed between them.

> [!NOTE]
> This is a community port maintained by [Rivervo](https://github.com/rivervo). It is not an official package of Spatie. It follows spatie/laravel-model-states **2.14.3**: the same concepts, the same values in the state column, the same transition rules and the same `StateChanged` event, with Rust naming. All credit for the design goes to Spatie and the package's contributors.

- [Installation](#installation)
- [Configuring states](#configuring-states)
- [Serializing states](#serializing-states)
- [Listing states](#listing-states)
- [Transitions](#transitions)
- [Custom transition classes](#custom-transition-classes)
- [Retrieving transitionable states](#retrieving-transitionable-states)
- [Transition events](#transition-events)
- [Query scopes](#query-scopes)
- [Errors](#errors)
- [Testing](#testing)
- [Differences from PHP](#differences-from-php)
- [Not yet ported (planned for a later release)](#not-yet-ported-planned-for-a-later-release)
- [License](#license)

## Installation

```shell
cargo add laravel-model-states
```

There is no service provider to register: the PHP provider only publishes the `default_transition` setting, which isn't ported yet (see [below](#not-yet-ported-planned-for-a-later-release)). A state column is an ordinary string column, so no migration ships with the package:

```rust
table.string("state");
```

## Configuring states

In PHP each state is a class extending an abstract base state. In Rust the base state is an enum with one variant per state. Derive `laravel::Enum` so the column stores each variant's Serde name, and implement `State`:

```rust
use laravel::prelude::*;
use laravel_model_states::{State, StateConfig};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Enum)]
pub enum PaymentState {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "paid")]
    Paid,
    #[serde(rename = "failed")]
    Failed,
}

impl State for PaymentState {
    const ALL: &'static [Self] = &[Self::Pending, Self::Paid, Self::Failed];

    fn config() -> StateConfig<Self> {
        StateConfig::new()
            .default(Self::Pending)
            .allow_transition(Self::Pending, Self::Paid)
            .allow_transition([Self::Pending, Self::Paid], Self::Failed)
    }
}
```

The column stores the Serde name. To read and write the same values as a PHP application, rename each variant to what PHP stores: the state's `$name` when it has one (`public static $name = 'paid'`), otherwise its class name (`#[serde(rename = "App\\States\\Paid")]`).

`StateConfig` has PHP's methods:

| PHP | Rust |
| --- | --- |
| `default(Pending::class)` | `.default(Self::Pending)` |
| `allowTransition(Pending::class, Paid::class)` | `.allow_transition(Self::Pending, Self::Paid)` |
| `allowTransition([A::class, B::class], C::class)` | `.allow_transition([Self::A, Self::B], Self::C)` |
| `allowTransition(A::class, B::class, AToB::class)` | `.allow_transition_using::<AToB>(Self::A, Self::B)` |
| `allowTransitions([[A::class, B::class], ...])` | `.allow_transitions([(Self::A, Self::B), ...])` |
| `allowAllTransitions()` | `.allow_all_transitions()` |
| `ignoreSameState()` | `.ignore_same_state()` |

Use the enum as a model field, and give new models the default state in the `creating` hook (PHP's `HasStates` does this on `creating`). Mark the field `#[default]` so `create!` may leave it out:

```rust
use laravel::model::{Draft, Hooks, model};
use laravel_model_states::set_default_state;

#[model(hooks)]
pub struct Payment {
    pub id: i64,
    #[default]
    pub state: PaymentState,
}

impl Hooks for Payment {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        set_default_state(draft, Payment::state);
        Ok(())
    }
}
```

## Serializing states

The state serializes as its name, both in the column and in JSON (PHP's `jsonSerialize` and `__toString`). `State` adds:

```rust
PaymentState::Paid.name();                    // "paid": getMorphClass() / getValue()
PaymentState::from_name("paid")?;             // PaymentState::Paid: make() / resolveStateClass()
payment.state.equals(PaymentState::Pending);  // equals(Pending::class)
payment.state.equals([PaymentState::Pending, PaymentState::Paid]);
```

`from_name` returns `UnknownState` for a name that isn't one of the states.

## Listing states

```rust
PaymentState::ALL;                         // every state: State::all()
PaymentState::names();                     // their names: getStateMapping()->keys()
PaymentState::config().default_state();    // Some(&PaymentState::Pending): getDefaultStateFor('state')
```

## Transitions

`HasStates` gives every model PHP's `$model->state->...` methods. Pass the state column first:

```rust
use laravel_model_states::HasStates;

payment.transition_to(Payment::state, PaymentState::Paid).await?;
```

The transition must be allowed by the config, otherwise it fails with `CouldNotPerformTransition::NotFound`. Without a custom transition, the default transition sets the column and saves the model, as PHP's `DefaultTransition` does; `payment.state` holds the new state afterwards.

```rust
payment.can_transition_to(Payment::state, PaymentState::Failed)?; // canTransitionTo(Failed::class)
```

## Custom transition classes

A custom transition implements `Transition`. `new` receives the model, the state column, the new state and the arguments passed to `transition_to_with` (PHP's `...$transitionArgs`); `can_transition` and `handle` are PHP's methods:

```rust
use laravel::model::Column;
use laravel_model_states::Transition;

pub struct PendingToFailed {
    message: String,
}

impl Transition for PendingToFailed {
    type Model = Payment;
    type State = PaymentState;
    type Args = String;

    fn new(_: &Payment, _: Column<Payment, PaymentState>, _: PaymentState, message: String) -> Self {
        Self { message }
    }

    fn can_transition(&self, payment: &Payment) -> bool {
        !self.message.is_empty()
    }

    async fn handle(self, payment: &mut Payment) -> laravel::Result<()> {
        payment
            .update()
            .state(PaymentState::Failed)
            .error_message(self.message)
            .await
    }
}
```

Allow it in the config, and pass its arguments with `transition_to_with`:

```rust
StateConfig::new().allow_transition_using::<PendingToFailed>(Self::Pending, Self::Failed)

payment.transition_to_with(Payment::state, PaymentState::Failed, "Card declined".to_owned()).await?;
```

A transition without arguments uses `type Args = ();` and `transition_to`. When `can_transition` returns `false`, the transition fails with `CouldNotPerformTransition::NotAllowed`. `save_state(model, column, state)` does what the default transition does, for transitions that only add to it.

To run a transition yourself without checking the config, as PHP's `$payment->state->transition(new PendingToFailed(...))`:

```rust
payment.transition(Payment::state, PendingToFailed { message: "Card declined".to_owned() }).await?;
```

## Retrieving transitionable states

```rust
payment.transitionable_states(Payment::state)?;       // Vec<PaymentState>: transitionableStateInstances()
payment.transitionable_states_count(Payment::state)?; // transitionableStatesCount()
payment.has_transitionable_states(Payment::state)?;   // hasTransitionableStates()
```

The states come in the order they were allowed, and a state whose custom transition's `can_transition` says no is left out, as in PHP. For PHP's `transitionableStates()` (names), map the states with `State::name`.

## Transition events

After a transition's `handle`, the package dispatches `StateChanged<M, S>`:

```rust
use laravel::event::{Event, listener};
use laravel_model_states::StateChanged;

#[listener]
async fn payment_state_changed(event: Event<StateChanged<Payment, PaymentState>>) -> laravel::Result<()> {
    // event.initial_state, event.final_state, event.transition, event.model, event.field
    Ok(())
}
```

## Query scopes

```rust
use laravel_model_states::{StateScopes, where_state};

Payment::query().where_state(Payment::state, PaymentState::Paid).get().await?;
Payment::query().where_state(Payment::state, [PaymentState::Pending, PaymentState::Paid]).get().await?;
Payment::query().where_not_state(Payment::state, PaymentState::Failed).get().await?;

// orWhereState / orWhereNotState: combine the conditions with `|`.
Payment::query()
    .filter(where_state(Payment::state, PaymentState::Paid) | Payment::id.eq(1))
    .get()
    .await?;
```

## Errors

| PHP | Rust |
| --- | --- |
| `CouldNotPerformTransition` | `CouldNotPerformTransition` (an enum of the two below) |
| `TransitionNotFound` | `CouldNotPerformTransition::NotFound(TransitionNotFound)` |
| `TransitionNotAllowed` | `CouldNotPerformTransition::NotAllowed(TransitionNotAllowed)` |
| `InvalidConfig` | `InvalidConfig` |
| `UnknownState` | `UnknownState` |

The transition methods return `laravel::Result`; find the error with `error.downcast_ref::<CouldNotPerformTransition>()`. The messages are PHP's.

## Testing

The tests port the PHP package's `TransitionTest`, `StateTest`, `StateCastingTest` and `QueryBuilderTest`, where they map, on SQLite:

```shell
cargo test
```

## Differences from PHP

- States are enum variants instead of classes, so a state can't carry its own methods or properties; implement methods on the enum instead (`match self`).
- PHP finds the states in the base class's directory and with `registerState`; in Rust they're listed in `State::ALL`, which `allow_all_transitions` and `names()` use. `registerState` isn't needed.
- PHP's `$model->state->transitionTo(...)` is `model.transition_to(Model::state, ...)`: an enum value doesn't know its model or field, so the methods are on the model and take the column.
- Custom transitions get the model, column, new state and typed arguments in `new`, then the model again in `can_transition` and `handle`, instead of holding the model. Arguments are one value of the transition's `Args` type; passing another type, or none to a transition that takes some, fails with `InvalidConfig` (PHP fails with an argument error).
- `can_transition_to` and the `transitionable_states` methods return `Result`, for those `InvalidConfig` cases.
- The default state is set by `set_default_state` in the `creating` hook; there is no unsaved model to initialise as PHP's `new Model()` does.
- `StateChanged.transition` is the transition's type name (the transition itself is consumed by `handle`), and the initial and final states aren't optional, since the state columns aren't nullable.
- `allow_all_transitions` with no states records the `InvalidConfig` error, which the transition methods return, instead of throwing while building the config.
- Errors name types with Rust's type names.

## Not yet ported (planned for a later release)

- Nullable state columns (`Option<S>`).
- The `ValidStateRule` validation rule.
- The `model-states.default_transition` setting and custom default transition classes.
- Custom `StateChanged` events (`stateChangedEvent()`).
- PHP attributes (`#[AllowTransition]`, `#[DefaultState]`, `#[IgnoreSameState]`, `#[RegisterState]`) and `registerStatesFromDirectory`: Rust has no runtime discovery; `StateConfig` covers them.
- Dependency injection into `handle()`.
- `getStates()` / `getStatesFor()` / `getDefaultStates()` across all state fields of a model.

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
