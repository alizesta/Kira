use kira_news::fetch::Guard;
use kira_news::service::{NewsService, PostGenerator};
use kira_news::store::NewItem;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

struct PromptRecorder {
    prompts: Arc<Mutex<Vec<(String, String, String)>>>,
}

impl PostGenerator for PromptRecorder {
    fn generate(
        &self,
        character: &str,
        system: &str,
        user: &str,
        _cancellation: &AtomicBool,
    ) -> Result<String, String> {
        self.prompts.lock()
            .map_err(|_| "prompt recorder lock poisoned".to_owned())?
            .push((character.to_owned(), system.to_owned(), user.to_owned()));
        Ok(r#"{"posts":[]}"#.to_owned())
    }
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_secs_f64()
}

#[test]
fn refresh_prompt_contains_only_the_requested_characters_profile_and_feed() {
    let directory = tempfile::tempdir().expect("temporary news directory");
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let service = NewsService::open(
        directory.path(),
        Guard::offline(),
        Arc::new(PromptRecorder { prompts: prompts.clone() }),
        Arc::new(now),
    ).expect("open news service");

    service.set_profile_style_provider(Arc::new(|character| {
        Ok(format!("PROFILE_CONTEXT::{character}"))
    })).expect("install canonical profile reader");

    for character in ["kira", "ren", "mika"] {
        service.store().upsert_items(
            character,
            &[NewItem {
                title: format!("{character} unique feed fixture"),
                summary: format!("Only the {character} feed should appear in this prompt."),
                url: format!("https://{character}.fixture.test/story"),
                category: "general".to_owned(),
                source_label: "Fixture".to_owned(),
                ..NewItem::default()
            }],
            "",
            now(),
        ).expect("insert character-specific pending evidence");
        service.refresh_character(character);
    }

    let prompts = prompts.lock().expect("read captured prompts");
    assert_eq!(prompts.len(), 3);
    for (character, system, user) in prompts.iter() {
        assert!(system.contains(&format!("PROFILE_CONTEXT::{character}")));
        assert!(user.contains(&format!("{character} unique feed fixture")));
        for other in ["kira", "ren", "mika"] {
            if other != character {
                assert!(!system.contains(&format!("PROFILE_CONTEXT::{other}")));
                assert!(!user.contains(&format!("{other} unique feed fixture")));
                assert!(!user.contains(&format!("https://{other}.fixture.test")));
            }
        }
    }
}
