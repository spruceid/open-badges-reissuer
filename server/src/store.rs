//! Short-lived, single-use values: pre-authorized codes, access tokens and
//! nonces.

use std::{
	collections::HashMap,
	future::Future,
	sync::Mutex,
	time::{Duration, Instant},
};

use redis::{AsyncCommands, aio::ConnectionManager};

#[derive(Debug, thiserror::Error)]
#[error("store: {0}")]
pub struct StoreError(String);

/// Single use comes from [`Store::take`], which removes the value. [`Store::get`]
/// reads a value and leaves it.
///
/// The futures are `Send` because axum runs handlers on a multi-thread
/// runtime. An `async fn` in a trait does not promise that.
pub trait Store: Send + Sync + 'static {
	fn put(
		&self,
		key: &str,
		value: Vec<u8>,
		ttl: Duration,
	) -> impl Future<Output = Result<(), StoreError>> + Send;

	fn get(&self, key: &str) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send;

	/// Atomic get-and-delete. Single use depends on this: with a separate get
	/// and delete, two concurrent requests can both read the value.
	fn take(&self, key: &str) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send;
}

/// The lock is held only for map operations, and none of them panics.
const POISONED: &str = "a holder of the store lock panicked";

/// One process only. Values are lost on restart.
#[derive(Default)]
pub struct Memory(Mutex<HashMap<String, (Vec<u8>, Instant)>>);

impl Store for Memory {
	async fn put(&self, key: &str, value: Vec<u8>, ttl: Duration) -> Result<(), StoreError> {
		let now = Instant::now();
		let mut entries = self.0.lock().expect(POISONED);
		entries.retain(|_, (_, expires)| *expires > now);
		entries.insert(key.to_owned(), (value, now + ttl));
		Ok(())
	}

	async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError> {
		let entries = self.0.lock().expect(POISONED);
		Ok(entries
			.get(key)
			.filter(|(_, expires)| *expires > Instant::now())
			.map(|(value, _)| value.clone()))
	}

	async fn take(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError> {
		let entry = self.0.lock().expect(POISONED).remove(key);
		Ok(entry
			.filter(|(_, expires)| *expires > Instant::now())
			.map(|(value, _)| value))
	}
}

/// Valkey or Redis 6.2 or later (`GETDEL`). Survives restarts and serves
/// more than one replica.
pub struct Valkey(ConnectionManager);

impl Valkey {
	pub async fn connect(url: &str) -> Result<Self, StoreError> {
		let client = redis::Client::open(url).map_err(StoreError::from)?;
		Ok(Self(client.get_connection_manager().await?))
	}
}

impl Store for Valkey {
	async fn put(&self, key: &str, value: Vec<u8>, ttl: Duration) -> Result<(), StoreError> {
		let mut connection = self.0.clone();
		Ok(connection.set_ex(key, value, ttl.as_secs()).await?)
	}

	async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError> {
		let mut connection = self.0.clone();
		Ok(connection.get(key).await?)
	}

	async fn take(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError> {
		let mut connection = self.0.clone();
		Ok(connection.get_del(key).await?)
	}
}

impl From<redis::RedisError> for StoreError {
	fn from(error: redis::RedisError) -> Self {
		Self(error.to_string())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[tokio::test]
	async fn takes_a_value_once() {
		let store = Memory::default();
		store
			.put("k", b"v".to_vec(), Duration::from_secs(60))
			.await
			.unwrap();
		assert_eq!(store.get("k").await.unwrap(), Some(b"v".to_vec()));
		assert_eq!(store.take("k").await.unwrap(), Some(b"v".to_vec()));
		assert_eq!(store.take("k").await.unwrap(), None);
		assert_eq!(store.get("k").await.unwrap(), None);
	}

	#[tokio::test]
	async fn does_not_return_an_expired_value() {
		let store = Memory::default();
		store.put("k", b"v".to_vec(), Duration::ZERO).await.unwrap();
		assert_eq!(store.take("k").await.unwrap(), None);
	}
}
