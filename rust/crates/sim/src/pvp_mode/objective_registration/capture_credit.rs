use std::{collections::BTreeSet, io, sync::Arc};

use bevy_ecs::world::World as EcsWorld;

use super::{MODE_ROOT_INSTANCE, ObjectiveInput};
use crate::{
    game_combat::{RoomScriptRequest, RoomSpatialFrame},
    pvp_mode::PvpObjectiveRuntime,
    room_primitives::MAP_ENTITY_BIT,
    room_script_world::{
        RoomScriptWorld,
        components::{
            RoomPlacementScriptVariables, RoomPublicationSample, RoomPublicationSubject,
            ScriptRequestsOutboxComponent,
        },
    },
    script_expr::{self, Scope},
    script_graph::Graph,
    script_init::Component,
    script_runtime::FRAME_MS,
    script_wire::Value,
    world::GAME_MODE_ENTITY,
};

const COMPLETION_CREDIT: u64 = 0x0240_0000_0000_0190;

pub(super) struct CaptureCredit {
    send: u16,
    completed_point: u32,
    participants: u32,
}

pub(super) struct CaptureCompletion {
    point: u32,
    targets: Value,
    spatial: Arc<RoomSpatialFrame>,
}

impl CaptureCompletion {
    pub(super) fn sample(
        round: &PvpObjectiveRuntime,
        previous: ObjectiveInput,
        spatial: Option<Arc<RoomSpatialFrame>>,
        frame: u32,
    ) -> Option<Self> {
        let (point, _) = previous.point?;
        let capture = match round {
            PvpObjectiveRuntime::Assault(capture) => capture,
            PvpObjectiveRuntime::Hybrid(hybrid) => &hybrid.capture,
            _ => return None,
        };
        let completed = capture.points.get(previous.completed).filter(|stage| {
            capture.captured > previous.completed
                && (MAP_ENTITY_BIT | stage.spec.placeable) == point
        })?;
        let spatial = spatial
            .filter(|sample| sample.script_sample_time_ms() == u64::from(frame) * FRAME_MS)?;
        let targets = Value::Array(
            completed
                .capturing_bodies
                .iter()
                .copied()
                .map(Value::Entity)
                .collect(),
        );
        Some(Self {
            point,
            targets,
            spatial,
        })
    }
}

impl CaptureCredit {
    pub(super) fn bind(graph: &Graph, nodes: &mut BTreeSet<u16>) -> io::Result<Option<Self>> {
        let mut sends = graph.nodes.iter().filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptActionSendGameMessage"
                && node.literal_game_message_id() == Some(COMPLETION_CREDIT)
        });
        let Some(send) = sends.next() else {
            return Ok(None);
        };
        let invalid =
            || io::Error::other("invalid authored capture completion recipient expression");
        let variables = send
            .field("m_targets.m_expression.m_dynamicVars")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(invalid)?;
        let [point, participants] = variables.as_slice() else {
            return Err(invalid());
        };
        if sends.next().is_some() {
            return Err(invalid());
        }
        let point = script_expr::dynamic(point)
            .map_err(io::Error::other)?
            .filter(|variable| variable.scope == Scope::Instance)
            .ok_or_else(invalid)?;
        let participants = script_expr::dynamic(participants)
            .map_err(io::Error::other)?
            .ok_or_else(invalid)?;
        nodes.insert(send.pos);
        Ok(Some(Self {
            send: send.pos,
            completed_point: point.id,
            participants: participants.id,
        }))
    }

    pub(super) fn dispatch(
        &self,
        ecs: &mut EcsWorld,
        mode: &mut Component,
        completion: CaptureCompletion,
    ) -> io::Result<Vec<RoomScriptRequest>> {
        // The compatibility round supplies its final physical capture sample.
        // The mode action resolves the completed placement and its body targets.
        let CaptureCompletion {
            point,
            targets,
            spatial,
        } = completion;
        ecs.resource_mut::<RoomPlacementScriptVariables>()
            .0
            .get_mut(&point)
            .ok_or_else(|| io::Error::other("missing completed point variable source"))?
            .insert(self.participants, targets);
        let subject = ecs
            .spawn((
                RoomPublicationSubject {
                    wire: GAME_MODE_ENTITY,
                    position: None,
                },
                RoomPublicationSample {
                    time_ms: spatial.script_sample_time_ms(),
                    spatial,
                },
                ScriptRequestsOutboxComponent::default(),
            ))
            .id();
        let mut host = RoomScriptWorld::new(ecs, subject);
        let result = mode
            .set_instance_variable(
                MODE_ROOT_INSTANCE,
                self.completed_point,
                Value::Entity(point),
                &mut host,
            )
            .and_then(|()| mode.run_host_action(MODE_ROOT_INSTANCE, self.send, &mut host))
            .map_err(io::Error::other);
        let requests = ecs
            .get_mut::<ScriptRequestsOutboxComponent>(subject)
            .ok_or_else(|| io::Error::other("missing capture completion outbox"))?
            .script_requests
            .take();
        ecs.despawn(subject);
        if !result? {
            return Err(io::Error::other(
                "authored capture completion send did not run",
            ));
        }
        Ok(requests)
    }
}
