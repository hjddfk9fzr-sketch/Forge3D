use crate::{
    presentation::{Widget, WidgetKind},
    runtime::{Object, Scene, Shape},
    visual_logic::{Action, Event, Rule, Value},
    workspace::Project,
};

fn rule(id: &str, event: Event, actions: Vec<Action>) -> Rule {
    Rule {
        id: id.into(),
        event,
        conditions: vec![],
        actions,
    }
}

fn room(title: &str) -> Scene {
    let mut scene = Scene::empty();
    scene.title = title.into();
    scene.presentation.widgets.push(Widget {
        rect: [0.05, 0.05, 0.8, 0.12],
        kind: WidgetKind::Text { text: title.into() },
    });
    scene
}

fn level(title: &str, destination: &str, shape: Shape) -> Result<Scene, String> {
    let mut scene = room(title);
    let id = scene.add_object(Object::new("Transit beacon", shape))?;
    scene.presentation.widgets.push(Widget {
        rect: [0.05, 0.8, 0.4, 0.13],
        kind: WidgetKind::Button {
            id: "depart".into(),
            text: "Depart".into(),
            key: None,
            action: None,
        },
    });
    scene
        .logic
        .variables
        .insert("trips".into(), Value::Integer(0));
    scene.logic.rules = vec![
        rule(
            "prepare",
            Event::Start,
            vec![Action::Preload {
                id: destination.into(),
            }],
        ),
        rule(
            "departure",
            Event::Ui {
                button: "depart".into(),
            },
            vec![
                Action::Call {
                    id: "count-trip".into(),
                },
                Action::Despawn { object: id },
                Action::Travel {
                    id: destination.into(),
                    loading: "loading".into(),
                },
            ],
        ),
        rule(
            "count-trip",
            Event::Subgraph,
            vec![Action::Add {
                variable: "trips".into(),
                amount: 1,
            }],
        ),
    ];
    Ok(scene)
}

pub(super) fn project() -> Result<Project, String> {
    let mut project = Project::new("station", &room("Station"))?;
    project.add_scene("loading", &room("Loading next station…"))?;
    project.add_scene("observatory", &room("Observatory"))?;
    project.update_scene("station", &level("Station", "observatory", Shape::Cube)?)?;
    project.update_scene(
        "observatory",
        &level("Observatory", "station", Shape::Sphere)?,
    )?;
    Ok(project)
}
