//! Persistent lobby event publication independent of profile saves.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum PublishableEvent {
    Archives,
}

impl PublishableEvent {
    fn name(self) -> &'static str {
        match self {
            Self::Archives => "archives",
        }
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EventPublication {
    events: Vec<PublishableEvent>,
}

impl EventPublication {
    fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.events.iter().map(|event| event.name())
    }
}

pub struct PublishedEvents {
    path: PathBuf,
    publication: Mutex<EventPublication>,
}

impl PublishedEvents {
    pub fn load(directory: &Path) -> io::Result<Self> {
        let path = directory.join("gm-events.json");
        let publication = match fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("gm-events.json: {error}"),
                )
            })?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => EventPublication::default(),
            Err(error) => return Err(error),
        };
        Ok(Self {
            path,
            publication: Mutex::new(publication),
        })
    }

    /// Take one snapshot for the lifetime of a login session. Published
    /// events take the earliest slots in the limited seasonal Arcade rotation.
    pub fn for_profile(&self, personal: &[String]) -> io::Result<Vec<String>> {
        let publication = self
            .publication
            .lock()
            .map_err(|_| io::Error::other("event publication lock poisoned"))?;
        Ok(publication
            .names()
            .map(str::to_owned)
            .chain(
                personal
                    .iter()
                    .filter(|name| {
                        !publication
                            .names()
                            .any(|event| name.trim().eq_ignore_ascii_case(event))
                    })
                    .cloned(),
            )
            .collect())
    }

    pub fn status(&self) -> io::Result<Vec<&'static str>> {
        let publication = self
            .publication
            .lock()
            .map_err(|_| io::Error::other("event publication lock poisoned"))?;
        Ok(publication.names().collect())
    }

    pub fn publish(&self, event: &str) -> io::Result<Vec<&'static str>> {
        let event = match event {
            "archives" => PublishableEvent::Archives,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "unknown publishable event",
                ));
            }
        };
        let mut publication = self
            .publication
            .lock()
            .map_err(|_| io::Error::other("event publication lock poisoned"))?;
        if !publication.events.contains(&event) {
            let mut next = publication.clone();
            next.events.push(event);
            let bytes = serde_json::to_vec_pretty(&next).map_err(io::Error::other)?;
            let directory = self
                .path
                .parent()
                .ok_or_else(|| io::Error::other("publication file has no parent directory"))?;
            let mut file = tempfile::NamedTempFile::new_in(directory)?;
            file.write_all(&bytes)?;
            file.as_file().sync_all()?;
            file.persist(&self.path).map_err(|error| error.error)?;
            *publication = next;
        }
        Ok(publication.names().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn published_events_are_persistent_idempotent_and_prioritized() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/behavior/gm-event-publication-v1.json"
        ))
        .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let events = PublishedEvents::load(directory.path()).unwrap();
        let path = directory.path().join("gm-events.json");
        let event = fixture["input"]["publish"]["event"].as_str().unwrap();
        assert_eq!(
            serde_json::json!({"events": events.status().unwrap()}),
            fixture["expected"]["unpublished"]
        );
        assert_eq!(
            events.publish("winter").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(!path.exists());

        fs::create_dir(&path).unwrap();
        assert!(events.publish(event).is_err());
        assert!(events.status().unwrap().is_empty());
        fs::remove_dir(&path).unwrap();

        let wanted = &fixture["expected"]["published"];
        std::thread::scope(|scope| {
            let first = scope.spawn(|| events.publish(event).unwrap());
            let second = scope.spawn(|| events.publish(event).unwrap());
            assert_eq!(
                serde_json::json!({"events": first.join().unwrap()}),
                *wanted
            );
            assert_eq!(
                serde_json::json!({"events": second.join().unwrap()}),
                *wanted
            );
        });
        let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(saved, *wanted);
        let reopened = PublishedEvents::load(directory.path()).unwrap();
        for profile in fixture["expected"]["profiles"].as_array().unwrap() {
            let personal: Vec<String> = serde_json::from_value(profile["events"].clone()).unwrap();
            let expected: Vec<String> =
                serde_json::from_value(profile["effective"].clone()).unwrap();
            assert_eq!(events.for_profile(&personal).unwrap(), expected);
            assert_eq!(reopened.for_profile(&personal).unwrap(), expected);
        }
    }
}
