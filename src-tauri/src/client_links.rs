//! Only the native process keeps the parsed link while the user reviews it.
//! Neither preview nor confirmation performs a network operation.
use crate::{mutate, AppState, Snapshot};
use moth_core::{parse_client_link, ClientLink, ClientLinkSummary, SubscriptionInput};
use serde::Serialize;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;
use zeroize::Zeroizing;

const LIFETIME: Duration = Duration::from_secs(300);
const EXPIRED: &str = "Предпросмотр недействителен. Вставьте ссылку заново";

#[derive(Default)]
pub struct LinkState(Mutex<Option<Staged>>);

struct Staged {
    token: Uuid,
    created: Instant,
    action: ClientLink,
}

#[derive(Serialize)]
pub struct Preview {
    token: Uuid,
    summary: ClientLinkSummary,
}

#[derive(Serialize)]
pub struct Confirmed {
    snapshot: Snapshot,
    subscription: Option<Uuid>,
}

impl LinkState {
    fn preview(&self, text: &str) -> Result<Preview, String> {
        let mut pending = self.0.lock().map_err(|_| EXPIRED)?;
        *pending = None;
        let action = parse_client_link(text)?;
        let token = Uuid::new_v4();
        let summary = action.summary();
        *pending = Some(Staged {
            token,
            created: Instant::now(),
            action,
        });
        Ok(Preview { token, summary })
    }

    fn discard(&self, token: Uuid) {
        if let Ok(mut pending) = self.0.lock() {
            if pending.as_ref().is_some_and(|p| p.token == token) {
                *pending = None;
            }
        }
    }

    fn confirm<T>(
        &self,
        token: Uuid,
        apply: impl FnOnce(&ClientLink) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut pending = self.0.lock().map_err(|_| EXPIRED)?;
        let staged = pending
            .as_ref()
            .filter(|p| p.token == token)
            .ok_or(EXPIRED)?;
        if staged.created.elapsed() >= LIFETIME {
            *pending = None;
            return Err(EXPIRED.into());
        }
        let result = apply(&staged.action)?;
        *pending = None;
        Ok(result)
    }
}

#[tauri::command]
pub fn preview_client_link(
    text: String,
    links: tauri::State<LinkState>,
) -> Result<Preview, String> {
    links.preview(&Zeroizing::new(text))
}

#[tauri::command]
pub fn discard_client_link(token: Uuid, links: tauri::State<LinkState>) {
    links.discard(token);
}

#[tauri::command]
pub fn confirm_client_link(
    token: Uuid,
    input: Option<SubscriptionInput>,
    state: tauri::State<AppState>,
    links: tauri::State<LinkState>,
) -> Result<Confirmed, String> {
    links.confirm(token, |action| {
        let mut subscription = None;
        let snapshot = mutate(&state, |library| {
            subscription = action.apply(library, input)?;
            library.validate().map_err(str::to_owned)
        })?;
        Ok(Confirmed {
            snapshot,
            subscription,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_single_use_and_a_late_cancel_never_discards_a_newer_preview() {
        let state = LinkState::default();
        let first = state
            .preview("happ://add/https://a.invalid/private")
            .unwrap();
        let second = state
            .preview("happ://add/https://b.invalid/private")
            .unwrap();
        state.discard(first.token);
        assert!(state.confirm(first.token, |_| Ok(())).is_err());
        assert!(state
            .confirm(second.token, |_| Err::<(), _>("save failed".into()))
            .is_err());
        let serialized = serde_json::to_string(&second).unwrap();
        assert!(serialized.contains("b.invalid") && !serialized.contains("private"));
        state.confirm(second.token, |link| {
            assert!(matches!(link, ClientLink::Subscription {origin, ..} if origin=="https://b.invalid"));
            Ok(())
        }).unwrap();
        assert!(state.confirm(second.token, |_| Ok(())).is_err());
    }

    #[test]
    fn cancelled_expired_or_replaced_links_never_reach_the_library() {
        let state = LinkState::default();
        let preview = || {
            state
                .preview("happ://add/trojan://synthetic@a.invalid:443")
                .unwrap()
        };
        let cancel = preview();
        state.discard(cancel.token);
        let never = |_: &ClientLink| -> Result<(), String> { panic!("unexpected library change") };
        assert!(state.confirm(cancel.token, never).is_err());
        let expired = preview();
        state.0.lock().unwrap().as_mut().unwrap().created = Instant::now() - LIFETIME;
        assert!(state.confirm(expired.token, never).is_err());
        let replaced = preview();
        assert!(state.preview("happ://add/bad").is_err());
        assert!(state.confirm(replaced.token, never).is_err());
    }
}
