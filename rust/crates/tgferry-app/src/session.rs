//! The one Telegram session of the app: login plus the account calls behind one trait object, so the app code is the
//! same for the fake demo account, a scripted fake in tests and the real `MTProto` client (feature `mtproto`).

use std::ops::ControlFlow;

use tgferry_core::chunk::{MessagePage, Query};
use tgferry_core::config;
use tgferry_core::fake::{DemoLogin, FakeAccount};
use tgferry_core::login::{Login, LoginStep};
use tgferry_core::model::{ChatId, ChatInfo, ContentStats, Message, MessageId};
use tgferry_core::overview::{ChatCounts, HistoryPage};
use tgferry_core::paths::AppPaths;
use tgferry_core::traits::{Account, CallResult, SendId};

use crate::dto::{ApiError, ErrorCode};

/// Login and account calls of one Telegram account.
pub trait Session: Send {
    /// The login half.
    fn login(&mut self) -> &mut dyn Login;
    /// The account half (chats, messages, copy, delete).
    fn account(&mut self) -> &mut dyn Account;
}

impl<T: Login + Account + Send> Session for T {
    fn login(&mut self) -> &mut dyn Login {
        self
    }

    fn account(&mut self) -> &mut dyn Account {
        self
    }
}

/// How the app opens its session (connects to Telegram, or builds the demo account).
pub type Factory = Box<dyn Fn(&AppPaths) -> Result<Box<dyn Session>, ApiError> + Send + Sync>;

/// The demo account: a fake login in front of the fake chats. State (sent and deleted messages) lives as long as the
/// app runs.
#[derive(Debug, Default)]
pub struct DemoSession {
    login: DemoLogin,
    account: Option<FakeAccount>,
}

impl DemoSession {
    /// A demo login in front of `account` (tests give it their own chats).
    #[must_use]
    pub fn with_account(account: FakeAccount) -> Self {
        Self {
            login: DemoLogin::default(),
            account: Some(account),
        }
    }

    fn fake(&mut self) -> &mut FakeAccount {
        self.account.get_or_insert_with(FakeAccount::demo)
    }
}

impl Login for DemoSession {
    fn request_code(&mut self, phone: &str) -> CallResult<LoginStep> {
        self.login.request_code(phone)
    }

    fn submit_code(&mut self, code: &str) -> CallResult<LoginStep> {
        self.login.submit_code(code)
    }

    fn submit_password(&mut self, password: &str) -> CallResult<LoginStep> {
        self.login.submit_password(password)
    }

    fn step(&self) -> LoginStep {
        self.login.step()
    }

    fn sign_out(&mut self) -> CallResult<()> {
        self.login.sign_out()
    }
}

impl Account for DemoSession {
    fn chats(&mut self) -> CallResult<Vec<ChatInfo>> {
        self.fake().chats()
    }

    fn recent_chats(&mut self, limit: usize) -> CallResult<Vec<ChatInfo>> {
        self.fake().recent_chats(limit)
    }

    fn search_chats(&mut self, query: &str, limit: usize) -> CallResult<Vec<ChatInfo>> {
        self.fake().search_chats(query, limit)
    }

    fn chats_watched(
        &mut self,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<ChatInfo>> {
        self.fake().chats_watched(watch)
    }

    fn recent_messages_watched(
        &mut self,
        chat: ChatId,
        limit: usize,
        watch: &mut dyn FnMut(usize) -> ControlFlow<()>,
    ) -> CallResult<Vec<Message>> {
        self.fake().recent_messages_watched(chat, limit, watch)
    }

    fn messages(&mut self, chat: ChatId) -> CallResult<Vec<Message>> {
        self.fake().messages(chat)
    }

    fn chat_content(&mut self, chat: ChatId) -> CallResult<ContentStats> {
        self.fake().chat_content(chat)
    }

    fn recent_messages(&mut self, chat: ChatId, limit: usize) -> CallResult<Vec<Message>> {
        self.fake().recent_messages(chat, limit)
    }

    fn chat_counts(&mut self, chat: ChatId) -> CallResult<ChatCounts> {
        self.fake().chat_counts(chat)
    }

    fn history_page(
        &mut self,
        chat: ChatId,
        before: Option<MessageId>,
        limit: usize,
    ) -> CallResult<HistoryPage> {
        self.fake().history_page(chat, before, limit)
    }

    fn messages_page(
        &mut self,
        chat: ChatId,
        query: &Query,
        after: Option<MessageId>,
        limit: usize,
    ) -> CallResult<MessagePage> {
        self.fake().messages_page(chat, query, after, limit)
    }

    fn resolve(&mut self, reference: &str) -> CallResult<ChatInfo> {
        self.fake().resolve(reference)
    }

    fn delete_messages(&mut self, chat: ChatId, messages: &[MessageId]) -> CallResult<()> {
        self.fake().delete_messages(chat, messages)
    }

    fn download(&mut self, message: &Message) -> CallResult<Vec<u8>> {
        self.fake().download(message)
    }

    fn forward(
        &mut self,
        from: ChatId,
        messages: &[MessageId],
        sends: &[SendId],
        to: ChatId,
    ) -> CallResult<()> {
        self.fake().forward(from, messages, sends, to)
    }

    fn send_copy(
        &mut self,
        message: &Message,
        data: Vec<u8>,
        send: SendId,
        to: ChatId,
    ) -> CallResult<()> {
        self.fake().send_copy(message, data, send, to)
    }

    fn send_album(
        &mut self,
        items: &[(Message, Vec<u8>)],
        sends: &[SendId],
        to: ChatId,
    ) -> CallResult<()> {
        self.fake().send_album(items, sends, to)
    }
}

/// The factory of the demo mode.
pub fn demo_factory() -> Factory {
    Box::new(|_| Ok(Box::new(DemoSession::default())))
}

/// The factory of the real mode: needs the saved api keys, then connects with the saved session (feature `mtproto`).
/// Without the feature it answers `not_implemented`.
pub fn real_factory() -> Factory {
    Box::new(|paths| {
        let keys = config::load_credentials(&paths.credentials_file())
            .map_err(|e| ApiError::new(ErrorCode::Files, e.to_string()))?
            .ok_or_else(|| {
                ApiError::new(ErrorCode::NoCredentials, "save api_id and api_hash first")
            })?;
        connect(keys, paths)
    })
}

/// Whether this build contains the real Telegram client.
pub const REAL_CLIENT_BUILT: bool = cfg!(feature = "mtproto");

#[cfg(feature = "mtproto")]
fn connect(keys: config::Credentials, paths: &AppPaths) -> Result<Box<dyn Session>, ApiError> {
    use tgferry_core::mtproto::MtprotoAccount;
    paths
        .ensure()
        .map_err(|e| ApiError::new(ErrorCode::Files, e.to_string()))?;
    let account = MtprotoAccount::connect(keys, paths.session_file())
        .map_err(|e| ApiError::new(ErrorCode::Telegram, e.to_string()))?;
    Ok(Box::new(account))
}

#[cfg(not(feature = "mtproto"))]
fn connect(_keys: config::Credentials, _paths: &AppPaths) -> Result<Box<dyn Session>, ApiError> {
    Err(ApiError::new(
        ErrorCode::NotImplemented,
        "this build has no Telegram client (build with --features mtproto); start the app with --demo",
    ))
}
