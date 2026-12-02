//! A port of the PHP package's `TransitionTest`, `StateTest`, `StateCastingTest` and
//! `QueryBuilderTest`, where they map. Attributes, directory discovery, custom default
//! transitions, custom events and the validation rule aren't ported (see the README).

mod common;

use common::*;
use laravel::db::{self, Condition};
use laravel::event;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_model_states::{
    CouldNotPerformTransition, DefaultTransition, HasStates, InvalidConfig, State, StateChanged, StateScopes,
    TransitionNotAllowed, TransitionNotFound, UnknownState, where_state,
};

async fn model(state: ModelState) -> TestModel {
    create!(TestModel { state: state }).await.expect("a model")
}

fn not_found(error: &laravel::Error) -> &TransitionNotFound {
    match error.downcast_ref::<CouldNotPerformTransition>() {
        Some(CouldNotPerformTransition::NotFound(error)) => error,
        other => panic!("expected TransitionNotFound, got {other:?} ({error})"),
    }
}

async fn fresh(model: &TestModel) -> laravel::Result<TestModel> {
    TestModel::find_or_fail(model.id).await
}

// TransitionTest

#[laravel::test(app = create)]
async fn allowed_transition(_app: Application) -> laravel::Result<()> {
    let mut model = model(ModelState::StateA).await;
    model.transition_to(TestModel::state, ModelState::StateB).await?;
    assert_eq!(model.state, ModelState::StateB);
    assert_eq!(fresh(&model).await?.state, ModelState::StateB);
    Ok(())
}

#[laravel::test(app = create)]
async fn allowed_transition_with_morph_name(_app: Application) -> laravel::Result<()> {
    let mut model = model(ModelState::StateA).await;
    let state_d = ModelState::from_name(&ModelState::StateD.name())?;
    model.transition_to(TestModel::state, state_d).await?;
    assert_eq!(fresh(&model).await?.state, ModelState::StateD);
    Ok(())
}

#[laravel::test(app = create)]
async fn allowed_transition_configured_with_multiple_from(_app: Application) -> laravel::Result<()> {
    let mut a = model(ModelState::StateA).await;
    a.transition_to(TestModel::state, ModelState::StateC).await?;
    assert_eq!(fresh(&a).await?.state, ModelState::StateC);

    let mut b = model(ModelState::StateB).await;
    b.transition_to(TestModel::state, ModelState::StateC).await?;
    assert_eq!(fresh(&b).await?.state, ModelState::StateC);
    Ok(())
}

#[laravel::test(app = create)]
async fn disallowed_transition(_app: Application) -> laravel::Result<()> {
    let mut model = model(ModelState::StateB).await;
    let error = model
        .transition_to(TestModel::state, ModelState::StateA)
        .await
        .unwrap_err();
    let error = not_found(&error);
    assert_eq!(error.from, "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateB");
    assert_eq!(error.to, "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateA");
    assert_eq!(fresh(&model).await?.state, ModelState::StateB);
    Ok(())
}

#[laravel::test(app = create)]
async fn fails_transition_to_same_state_when_not_allowed(_app: Application) -> laravel::Result<()> {
    let mut model = model(ModelState::StateA).await;
    let error = model
        .transition_to(TestModel::state, ModelState::StateA)
        .await
        .unwrap_err();
    not_found(&error);
    Ok(())
}

#[laravel::test(app = create)]
async fn custom_transition_test(_app: Application) -> laravel::Result<()> {
    let mut model = create!(TestModelWithCustomTransition {
        state: OtherModelState::StateX
    })
    .await?;
    model
        .transition_to_with(
            TestModelWithCustomTransition::state,
            OtherModelState::StateY,
            "my message".to_owned(),
        )
        .await?;
    let model = TestModelWithCustomTransition::find_or_fail(model.id).await?;
    assert_eq!(model.state, OtherModelState::StateY);
    assert_eq!(model.message.as_deref(), Some("my message"));
    Ok(())
}

#[laravel::test(app = create)]
async fn custom_transition_with_wrong_arguments(_app: Application) -> laravel::Result<()> {
    let mut model = create!(TestModelWithCustomTransition {
        state: OtherModelState::StateX
    })
    .await?;
    let error = model
        .transition_to(TestModelWithCustomTransition::state, OtherModelState::StateY)
        .await
        .unwrap_err();
    assert!(error.is::<InvalidConfig>());
    Ok(())
}

#[laravel::test(app = create)]
async fn directly_transition(_app: Application) -> laravel::Result<()> {
    let mut model = create!(TestModelWithCustomTransition {
        state: OtherModelState::StateX
    })
    .await?;
    let transition = CustomTransition {
        message: "my message".to_owned(),
    };
    model
        .transition(TestModelWithCustomTransition::state, transition)
        .await?;
    let model = TestModelWithCustomTransition::find_or_fail(model.id).await?;
    assert_eq!(model.state, OtherModelState::StateY);
    assert_eq!(model.message.as_deref(), Some("my message"));
    Ok(())
}

#[laravel::test(app = create)]
async fn test_cannot_transition(_app: Application) -> laravel::Result<()> {
    let mut model = create!(TestModelWithCustomTransition {
        state: OtherModelState::StateX
    })
    .await?;
    let error = model
        .transition(TestModelWithCustomTransition::state, CustomInvalidTransition)
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<CouldNotPerformTransition>(),
        Some(CouldNotPerformTransition::NotAllowed(TransitionNotAllowed { .. }))
    ));
    assert_eq!(
        error.to_string(),
        format!(
            "The transition `{}` is not allowed on model `{}` at the moment.",
            std::any::type_name::<CustomInvalidTransition>(),
            std::any::type_name::<TestModelWithCustomTransition>()
        )
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn custom_transition_blocks_can_transition_to(_app: Application) -> laravel::Result<()> {
    let model = create!(TestModelWithCustomTransition {
        state: OtherModelState::StateX
    })
    .await?;
    assert!(!model.can_transition_to(TestModelWithCustomTransition::state, OtherModelState::StateZ)?);
    assert!(model.can_transition_to_with(
        TestModelWithCustomTransition::state,
        OtherModelState::StateY,
        String::new()
    )?);
    Ok(())
}

#[laravel::test(app = create)]
async fn event_is_triggered_after_transition(_app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let mut model = model(ModelState::StateA).await;
    model.transition_to(TestModel::state, ModelState::StateB).await?;
    let id = model.id;
    events.assert_dispatched_where::<StateChanged<TestModel, ModelState>>(move |event| {
        event.transition == std::any::type_name::<DefaultTransition<TestModel, ModelState>>()
            && event.initial_state == ModelState::StateA
            && event.final_state == ModelState::StateB
            && event.model.id == id
            && event.field == "state"
    });
    Ok(())
}

#[laravel::test(app = create)]
async fn can_transition_twice(_app: Application) -> laravel::Result<()> {
    let mut model = model(ModelState::StateA).await;
    model.transition_to(TestModel::state, ModelState::StateB).await?;
    model.transition_to(TestModel::state, ModelState::StateC).await?;
    assert_eq!(fresh(&model).await?.state, ModelState::StateC);
    Ok(())
}

#[laravel::test(app = create)]
async fn ignore_transition_to_same_state(_app: Application) -> laravel::Result<()> {
    let mut model = create!(TestModelIgnoresSameState {
        state: IgnoreSameState::A
    })
    .await?;
    assert!(model.can_transition_to(TestModelIgnoresSameState::state, IgnoreSameState::A)?);
    model
        .transition_to(TestModelIgnoresSameState::state, IgnoreSameState::A)
        .await?;
    assert_eq!(model.state, IgnoreSameState::A);
    Ok(())
}

// StateTest

#[laravel::test]
async fn resolve_state_class() -> laravel::Result<()> {
    assert_eq!(ModelState::from_name("C")?, ModelState::StateC);
    assert_eq!(ModelState::from_name("4")?, ModelState::StateD);
    assert_eq!(
        ModelState::from_name("Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateE")?,
        ModelState::StateE
    );
    assert_eq!(ModelState::from_name("8")?, ModelState::StateH);
    assert_eq!(
        ModelState::from_name("Unknown"),
        Err(UnknownState {
            state: "Unknown".to_owned(),
            base: std::any::type_name::<ModelState>()
        })
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn transitionable_states(_app: Application) -> laravel::Result<()> {
    let a = model(ModelState::StateA).await;
    assert_eq!(
        a.transitionable_states(TestModel::state)?,
        [
            ModelState::StateB,
            ModelState::StateC,
            ModelState::StateD,
            ModelState::StateF
        ]
    );
    assert_eq!(
        a.transitionable_states(TestModel::state)?
            .iter()
            .map(State::name)
            .collect::<Vec<_>>(),
        [
            "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateB",
            "C",
            "4",
            "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\AnotherDirectory\\StateF"
        ]
    );
    assert_eq!(a.transitionable_states_count(TestModel::state)?, 4);
    assert!(a.has_transitionable_states(TestModel::state)?);

    let b = model(ModelState::StateB).await;
    assert_eq!(b.transitionable_states_count(TestModel::state)?, 1);

    let c = model(ModelState::StateC).await;
    assert!(c.transitionable_states(TestModel::state)?.is_empty());
    assert!(!c.has_transitionable_states(TestModel::state)?);
    Ok(())
}

#[laravel::test(app = create)]
async fn transitionable_states_with_custom_transition(_app: Application) -> laravel::Result<()> {
    let model = create!(TestModelWithCustomTransition {
        state: OtherModelState::StateX
    })
    .await?;
    // `StateY`'s transition takes a message; without one, PHP fails too.
    assert!(
        model
            .transitionable_states(TestModelWithCustomTransition::state)
            .is_err()
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn equals(_app: Application) -> laravel::Result<()> {
    let a = create!(TestModel {}).await?;
    let b = create!(TestModel {}).await?;
    assert!(a.state.equals(b.state));

    let c = model(ModelState::StateC).await;
    assert!(!a.state.equals(c.state));
    assert!(a.state.equals(ModelState::StateA));
    assert!(a.state.equals([ModelState::StateC, ModelState::StateA]));
    Ok(())
}

#[laravel::test(app = create)]
async fn can_transition_to(_app: Application) -> laravel::Result<()> {
    let a = model(ModelState::StateA).await;
    assert!(a.can_transition_to(TestModel::state, ModelState::StateB)?);
    assert!(a.can_transition_to(TestModel::state, ModelState::StateC)?);
    assert!(a.can_transition_to(TestModel::state, ModelState::StateF)?);

    let b = model(ModelState::StateB).await;
    assert!(!b.can_transition_to(TestModel::state, ModelState::StateB)?);
    assert!(!b.can_transition_to(TestModel::state, ModelState::StateA)?);
    Ok(())
}

#[laravel::test]
async fn get_default_states() -> laravel::Result<()> {
    assert_eq!(ModelState::config().default_state(), Some(&ModelState::StateA));
    assert_eq!(OtherModelState::config().default_state(), None);
    Ok(())
}

#[laravel::test]
async fn all() -> laravel::Result<()> {
    assert_eq!(
        ModelState::names(),
        [
            "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateA",
            "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateB",
            "C",
            "4",
            "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateE",
            "Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\AnotherDirectory\\StateF",
            "G",
            "8",
        ]
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn default_is_set_when_creating_a_new_model(_app: Application) -> laravel::Result<()> {
    let model = create!(TestModel {}).await?;
    assert_eq!(model.state, ModelState::StateA);
    assert_eq!(fresh(&model).await?.state, ModelState::StateA);
    Ok(())
}

#[laravel::test(app = create)]
async fn should_allow_all_transitions(_app: Application) -> laravel::Result<()> {
    let mut model = create!(TestModelAllowAllTransitions {}).await?;
    for state in [AllowAll::B, AllowAll::C] {
        for to in AllowAll::ALL {
            assert!(model.can_transition_to(TestModelAllowAllTransitions::state, *to)?);
        }
        model.transition_to(TestModelAllowAllTransitions::state, state).await?;
    }
    for to in AllowAll::ALL {
        assert!(model.can_transition_to(TestModelAllowAllTransitions::state, *to)?);
    }
    Ok(())
}

#[laravel::test(app = create)]
async fn allow_all_transitions_without_states(_app: Application) -> laravel::Result<()> {
    let mut model = create!(TestModelNoStates { state: NoStates::A }).await?;
    let error = model
        .transition_to(TestModelNoStates::state, NoStates::A)
        .await
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<InvalidConfig>(),
        Some(&InvalidConfig(format!(
            "No states registered for {}",
            std::any::type_name::<NoStates>()
        )))
    );
    Ok(())
}

#[laravel::test]
async fn is_stringable_and_returns_the_state_value() -> laravel::Result<()> {
    assert_eq!(ModelState::StateC.name(), "C");
    assert_eq!(ModelState::StateD.name(), "4");
    Ok(())
}

// StateCastingTest

#[laravel::test(app = create)]
async fn state_is_serialized_with_its_name(_app: Application) -> laravel::Result<()> {
    let a = model(ModelState::StateA).await;
    let c = model(ModelState::StateC).await;
    let d = model(ModelState::StateD).await;
    let stored: Vec<String> = db::table("test_models").order_by("id").pluck("state").await?;
    assert_eq!(
        stored,
        ["Spatie\\ModelStates\\Tests\\Dummy\\ModelStates\\StateA", "C", "4"]
    );
    assert_eq!(fresh(&a).await?.state, ModelState::StateA);
    assert_eq!(fresh(&c).await?.state, ModelState::StateC);
    assert_eq!(fresh(&d).await?.state, ModelState::StateD);
    Ok(())
}

#[laravel::test(app = create)]
async fn serializes_to_a_value_when_calling_to_array(_app: Application) -> laravel::Result<()> {
    let model = model(ModelState::StateC).await;
    assert_eq!(serde_json::to_value(&model)?["state"], "C");
    Ok(())
}

// QueryBuilderTest

#[laravel::test(app = create)]
async fn test_where_state(_app: Application) -> laravel::Result<()> {
    let model = model(ModelState::StateC).await;
    let count = |states: Vec<ModelState>| {
        TestModel::query()
            .where_state(TestModel::state, states)
            .filter(TestModel::id.eq(model.id))
            .count()
    };
    assert_eq!(count(vec![ModelState::StateC]).await?, 1);
    assert_eq!(count(vec![ModelState::from_name("C")?]).await?, 1);
    assert_eq!(count(vec![ModelState::StateA, ModelState::StateC]).await?, 1);
    assert_eq!(count(vec![ModelState::StateA]).await?, 0);
    assert_eq!(count(vec![ModelState::StateA, ModelState::StateB]).await?, 0);
    Ok(())
}

#[laravel::test(app = create)]
async fn test_where_not_state(_app: Application) -> laravel::Result<()> {
    let model = model(ModelState::StateC).await;
    let count = |states: Vec<ModelState>| {
        TestModel::query()
            .where_not_state(TestModel::state, states)
            .filter(TestModel::id.eq(model.id))
            .count()
    };
    assert_eq!(count(vec![ModelState::StateC]).await?, 0);
    assert_eq!(count(vec![ModelState::StateA, ModelState::StateC]).await?, 0);
    assert_eq!(count(vec![ModelState::StateA]).await?, 1);
    assert_eq!(count(vec![ModelState::StateA, ModelState::StateB]).await?, 1);
    Ok(())
}

#[laravel::test(app = create)]
async fn or_where_state(_app: Application) -> laravel::Result<()> {
    model(ModelState::StateA).await;
    model(ModelState::StateC).await;
    model(ModelState::StateD).await;
    let condition: Condition =
        where_state(TestModel::state, ModelState::StateA) | where_state(TestModel::state, ModelState::StateD);
    assert_eq!(TestModel::query().filter(condition).count().await?, 2);
    Ok(())
}
