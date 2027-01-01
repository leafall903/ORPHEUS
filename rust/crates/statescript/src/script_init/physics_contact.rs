use super::*;

/// A settled native physics contact in the order reported by the collision host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsContact {
    pub entities: [u32; 2],
    pub position: [f64; 3],
    pub direction_from_first: [f64; 3],
}

impl PhysicsContact {
    pub(crate) fn message_for(self, recipient: u32) -> Option<RoomMessage> {
        const CONTACT: u64 = 0x0240_0000_0000_1040;
        let [first, second] = self.entities;
        if first == second
            || !self
                .position
                .into_iter()
                .chain(self.direction_from_first)
                .all(f64::is_finite)
        {
            return None;
        }
        let (other, direction) = if recipient == first {
            (second, self.direction_from_first)
        } else if recipient == second {
            (first, self.direction_from_first.map(|axis| -axis))
        } else {
            return None;
        };
        Some(RoomMessage {
            id: CONTACT,
            parameters: Variables::from([
                (0x085b, Value::Vector(self.position)),
                (0x085c, Value::Vector(direction)),
                (0x093d, Value::Entity(other)),
            ]),
        })
    }
}

impl Component {
    /// Deliver the collision host's settled contact to a participating entity's scripts.
    pub fn queue_physics_contact(&mut self, contact: PhysicsContact) -> Result<usize, InitFault> {
        let Some(message) = contact.message_for(self.machine.snapshot.entity) else {
            return Ok(0);
        };
        self.queue_entity_message(message.id, message.parameters)
    }
}
