use std::collections::BTreeMap;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use soroban_sdk::testutils::{Address as _, EnvTestConfig};
use soroban_sdk::{Address, Env};

use crate::core::TestkitError;

/// A wrapper around [`soroban_sdk::Env`] that carries testkit state
/// (clock position, captured events, registered tokens) alongside the raw
/// SDK environment.
///
/// Every other module in this crate extends `TestEnv` with additional
/// methods (ledger control, event capture, token doubles, and so on) rather
/// than introducing separate handle types, so a single `TestEnv` is enough
/// to drive an entire test.
///
/// # Example
///
/// ```
/// use soroban_testkit::core::TestEnv;
///
/// let env = TestEnv::new();
/// let alice = env.address();
/// let bob = env.address();
/// assert_ne!(alice, bob);
/// ```
pub struct TestEnv {
    env: Env,
    // Retained so reset and clone_config preserve diagnostic snapshot settings.
    config: EnvTestConfig,
    // Consumed by the `money` module's seeded generators (Module 3).
    #[allow(dead_code)]
    seed: u64,
    // Per-environment override of the ledger close interval, in seconds.
    // `None` means "use the crate default"; the `ledger` module owns both
    // the default and the validation of overrides.
    close_interval_secs: Option<u64>,
}

impl TestEnv {
    /// Create a fresh environment with a deterministic starting ledger.
    ///
    /// Uses a non-reproducible seed for any future randomized value
    /// generation; use [`TestEnv::with_seed`] when a test needs to be
    /// reproducible.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestEnv;
    ///
    /// let a = TestEnv::new();
    /// let b = TestEnv::new();
    /// // Independent environments: mutating one's ledger doesn't affect the other.
    /// use soroban_sdk::testutils::Ledger;
    /// a.env().ledger().set_sequence_number(1_000);
    /// assert_ne!(a.env().ledger().get().sequence_number, b.env().ledger().get().sequence_number);
    /// ```
    pub fn new() -> Self {
        Self::with_seed(random_seed())
    }

    /// Wrap a preconfigured SDK environment with an explicit generator seed.
    ///
    /// This allows a test to set up a custom SDK ledger configuration before
    /// wrapping it in a `TestEnv`. The supplied environment's state is preserved
    /// and visible through the wrapper. The wrapper and the original environment
    /// share underlying host state.
    ///
    /// A later [`TestEnv::reset`] detaches the wrapper from the supplied host
    /// without mutating it, so a reset does not affect the original [`Env`].
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestEnv;
    /// use soroban_sdk::Env;
    ///
    /// let sdk_env = Env::new_with_config(soroban_sdk::testutils::EnvTestConfig {
    ///     capture_snapshot_at_drop: false,
    /// });
    /// let wrapped = TestEnv::from_env(&sdk_env, 42);
    /// assert_eq!(wrapped.seed(), 42);
    /// ```
    pub fn from_env(env: &Env, seed: u64) -> Self {
        Self {
            env: env.clone(),
            seed,
            close_interval_secs: None,
        }
    }

    /// Create an environment whose deterministic RNG seed is fixed, so that
    /// property tests using this crate's generators are reproducible.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestEnv;
    ///
    /// let a = TestEnv::with_seed(42);
    /// let b = TestEnv::with_seed(42);
    /// assert_eq!(a.address(), b.address());
    /// ```
    pub fn with_seed(seed: u64) -> Self {
        Self::with_seed_and_config(
            seed,
            EnvTestConfig {
                capture_snapshot_at_drop: false,
            },
        )
    }

    /// Create an environment with explicit SDK test configuration.
    ///
    /// Snapshot capture stays disabled for `new`, `default` and `with_seed`.
    /// Opting in writes SDK snapshots under `test_snapshots/` when the last
    /// handle to a nonempty environment is dropped in a named test thread.
    /// Both `reset` and `clone_config` preserve the chosen configuration.
    /// Resetting an opted-in environment can also capture its discarded state.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_sdk::testutils::EnvTestConfig;
    /// use soroban_testkit::core::TestEnv;
    ///
    /// let env = TestEnv::with_config(EnvTestConfig {
    ///     capture_snapshot_at_drop: true,
    /// });
    /// // A nonempty environment in a named test can now produce an SDK snapshot.
    /// let _address = env.address();
    /// ```
    pub fn with_config(config: EnvTestConfig) -> Self {
        Self::with_seed_and_config(random_seed(), config)
    }

    /// Create an environment with a fixed seed and explicit SDK test configuration.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_sdk::testutils::EnvTestConfig;
    /// use soroban_testkit::core::TestEnv;
    ///
    /// let mut env = TestEnv::with_seed_and_config(
    ///     42,
    ///     EnvTestConfig {
    ///         capture_snapshot_at_drop: true,
    ///     },
    /// );
    /// env.reset(); // Keeps both the seed and the snapshot setting.
    /// assert_eq!(env.address(), TestEnv::with_seed(42).address());
    /// ```
    pub fn with_seed_and_config(seed: u64, config: EnvTestConfig) -> Self {
        Self {
            env: Self::fresh_env(config.clone()),
            config,
            seed,
            close_interval_secs: None,
        }
    }

    /// Wrap a preconfigured SDK environment in a `TestEnv`, with an explicit
    /// generator seed.
    ///
    /// Use this when a test needs a custom SDK ledger setup before testkit
    /// helpers run. The wrapper does not copy `env`: it holds another handle
    /// to the same underlying host. Contracts registered, ledger settings
    /// changed, and storage written before wrapping are therefore visible
    /// through the wrapper, and changes made through the wrapper (for example
    /// [`TestEnv::advance_ledgers`]) are visible through `env` too.
    ///
    /// The wrapper has no ledger close interval override, so it follows the
    /// crate default (see [`TestEnv::with_ledger_close_interval`]).
    ///
    /// [`TestEnv::reset`] detaches the wrapper from the shared host by giving
    /// it a fresh environment. It does not change `env`: the supplied host
    /// keeps whatever state it had when the reset happened.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_sdk::testutils::{EnvTestConfig, Ledger};
    /// use soroban_sdk::Env;
    /// use soroban_testkit::core::TestEnv;
    ///
    /// let sdk_env = Env::new_with_config(EnvTestConfig {
    ///     capture_snapshot_at_drop: false,
    /// });
    /// sdk_env.ledger().set_sequence_number(5_000);
    ///
    /// let wrapped = TestEnv::from_env(&sdk_env, 42);
    /// assert_eq!(wrapped.sequence(), 5_000);
    /// ```
    pub fn from_env(env: &Env, seed: u64) -> Self {
        Self {
            env: env.clone(),
            seed,
            close_interval_secs: None,
        }
    }

    /// Create a new, isolated environment that carries this one's
    /// configuration but none of its state.
    ///
    /// The result is built exactly as [`TestEnv::with_seed`] would build it,
    /// then given the settings this environment was configured with:
    ///
    /// | Carried over | Not carried over |
    /// |---|---|
    /// | the RNG seed ([`TestEnv::with_seed`]) | the ledger clock position (`now`, `sequence`) |
    /// | the ledger close interval, if one was set ([`TestEnv::with_ledger_close_interval`]) | deployed contracts and their storage |
    /// | SDK snapshot capture configuration ([`TestEnv::with_config`]) | addresses, clients, and any other value created from this environment |
    /// | | ledger settings changed directly through [`TestEnv::env`] |
    ///
    /// An environment that never set a close interval stays that way: the
    /// clone follows the crate default rather than freezing today's value.
    ///
    /// The two environments share nothing afterwards — advancing the clock,
    /// deploying contracts, or generating addresses in one has no effect on
    /// the other. There is deliberately no `Clone` impl on `TestEnv` for the
    /// same reason: cloning a raw [`soroban_sdk::Env`] yields a second handle
    /// to the *same* underlying host, which would not be isolated.
    ///
    /// Only settings `TestEnv` itself tracks are carried over. Anything
    /// changed by reaching through [`TestEnv::env`] (for example
    /// `env().ledger().set(..)`) must be applied to the clone again.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestEnv;
    /// use std::time::Duration;
    ///
    /// let original = TestEnv::with_seed(7).with_ledger_close_interval(2);
    /// original.advance(Duration::from_secs(60));
    ///
    /// let copy = original.clone_config();
    /// // Configuration is carried over, the clock position is not...
    /// assert_eq!(copy.ledger_close_interval(), 2);
    /// assert_ne!(copy.now(), original.now());
    ///
    /// // ...and the two environments are isolated from each other.
    /// let before = original.now();
    /// copy.advance(Duration::from_secs(10));
    /// assert_eq!(original.now(), before);
    /// ```
    pub fn clone_config(&self) -> Self {
        Self {
            env: Self::fresh_env(self.config.clone()),
            config: self.config.clone(),
            seed: self.seed,
            close_interval_secs: self.close_interval_secs,
        }
    }

    /// Discard all state in this environment and return it to the condition
    /// [`TestEnv::with_seed`] would have built it in, keeping its
    /// configuration.
    ///
    /// After `reset`, this environment behaves exactly like
    /// [`TestEnv::clone_config`] of itself would have: the seed and any
    /// ledger close interval are kept (see [`TestEnv::clone_config`] for the
    /// full list of what is and is not carried over), and everything else —
    /// the ledger clock position, deployed contracts and their storage — is
    /// gone. Addresses are issued from the start again, so the first
    /// [`TestEnv::address`] after a reset equals the first one a freshly
    /// built environment with the same seed would return.
    ///
    /// Values created before the reset (addresses, contract clients, cloned
    /// [`soroban_sdk::Env`] handles) stay bound to the discarded state and
    /// keep observing it; they are not moved into the reset environment.
    /// Recreate them after resetting rather than reusing them.
    ///
    /// `reset` takes `&mut self`, so the borrow checker rejects a reset while
    /// a `&Env` obtained from [`TestEnv::env`] is still alive.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestEnv;
    /// use std::time::Duration;
    ///
    /// let pristine = TestEnv::with_seed(7);
    /// let (start_now, start_sequence) = (pristine.now(), pristine.sequence());
    ///
    /// let mut env = TestEnv::with_seed(7).with_ledger_close_interval(2);
    /// env.advance(Duration::from_secs(600));
    /// assert_ne!(env.now(), start_now);
    ///
    /// env.reset();
    /// // The clock is back at the starting ledger; the configuration is kept.
    /// assert_eq!((env.now(), env.sequence()), (start_now, start_sequence));
    /// assert_eq!(env.ledger_close_interval(), 2);
    /// ```
    pub fn reset(&mut self) {
        self.env = Self::fresh_env(self.config.clone());
    }

    /// Build the raw SDK environment every `TestEnv` starts from. Shared by
    /// construction, [`TestEnv::clone_config`] and [`TestEnv::reset`] so the
    /// three cannot drift apart.
    fn fresh_env(config: EnvTestConfig) -> Env {
        Env::new_with_config(config)
    }

    /// Escape hatch to the underlying SDK environment, for calls this crate
    /// does not wrap.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestEnv;
    ///
    /// let env = TestEnv::new();
    /// let _sdk_env: &soroban_sdk::Env = env.env();
    /// ```
    pub fn env(&self) -> &Env {
        &self.env
    }

    /// Generate a fresh random address.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestEnv;
    ///
    /// let env = TestEnv::new();
    /// let alice = env.address();
    /// let bob = env.address();
    /// assert_ne!(alice, bob);
    /// ```
    pub fn address(&self) -> Address {
        Address::generate(&self.env)
    }

    /// Generate `n` fresh addresses.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestEnv;
    ///
    /// let env = TestEnv::new();
    /// let addrs = env.addresses(3);
    /// assert_eq!(addrs.len(), 3);
    /// ```
    pub fn addresses(&self, n: usize) -> Vec<Address> {
        (0..n).map(|_| self.address()).collect()
    }

    /// Generate a deterministic lookup of role names to fresh addresses.
    ///
    /// Each role name maps to a unique generated address in a stable,
    /// deterministic order. The result is sorted by role name, so a test
    /// can rely on a consistent iteration order across runs.
    ///
    /// # Panics
    ///
    /// Panics if any role name is repeated or blank.
    /// Generate a lookup of role names to fresh addresses.
    ///
    /// Addresses are issued in the order the roles are given: the first role
    /// receives the first address [`TestEnv::addresses`] would return, the
    /// second role the second, and so on. Because generation is seeded, the
    /// same seed always produces the same assignment. The result is a
    /// [`BTreeMap`], so iteration visits roles in name order.
    ///
    /// Every name is checked before any address is generated, so a call that
    /// panics leaves this environment's address sequence untouched.
    ///
    /// # Panics
    ///
    /// Panics with a [`TestkitError::Misuse`] if a role name is blank (empty
    /// or whitespace only) or appears more than once.
    /// Generate a fixed-size array of fresh addresses for role fixtures.
    ///
    /// The array length can be inferred from a destructuring pattern or type
    /// annotation. An empty array does not advance address generation.
    ///
    /// # Example
    ///
    /// ```
    /// use soroban_testkit::core::TestEnv;
    ///
    /// let env = TestEnv::new();
    /// let roles = env.named_addresses(&["owner", "auditor"]);
    /// assert_eq!(roles.len(), 2);
    /// assert_ne!(roles["owner"], roles["auditor"]);
    /// ```
    pub fn named_addresses(&self, roles: &[&str]) -> BTreeMap<String, Address> {
        for (i, name) in roles.iter().enumerate() {
            if name.is_empty() {
                panic!(
                    "{}",
                    TestkitError::Misuse("blank role name".into()).to_string()
                );
            }
            for (j, other) in roles.iter().enumerate() {
                if i < j && name == other {
                    panic!(
                        "{}",
                        TestkitError::Misuse(format!("duplicate role name: {name:?}"))
                            .to_string()
                    );
                }
            }
        let mut seen = BTreeSet::new();
        for &name in roles {
            if name.trim().is_empty() {
                panic!("{}", TestkitError::Misuse("blank role name".into()));
            }
            if !seen.insert(name) {
                panic!(
                    "{}",
                    TestkitError::Misuse(format!("duplicate role name: {name:?}"))
                );
            }
        }

        roles
            .iter()
            .map(|name| (name.to_string(), self.address()))
            .collect()
            .map(|&name| (name.to_string(), self.address()))
            .collect()
    /// let [owner, signer, recipient] = env.address_array();
    /// assert_ne!(owner, signer);
    /// assert_ne!(owner, recipient);
    /// assert_ne!(signer, recipient);
    ///
    /// let empty: [soroban_sdk::Address; 0] = env.address_array();
    /// assert!(empty.is_empty());
    /// ```
    pub fn address_array<const N: usize>(&self) -> [Address; N] {
        std::array::from_fn(|_| self.address())
    }

    /// The seed this environment was constructed with, for use by other
    /// modules' random value generators.
    #[allow(dead_code)]
    pub(crate) fn seed(&self) -> u64 {
        self.seed
    }

    /// The ledger close interval configured for this environment, if any.
    pub(crate) fn close_interval_override(&self) -> Option<u64> {
        self.close_interval_secs
    }

    /// Record a ledger close interval for this environment. Callers are
    /// responsible for validating `secs`.
    pub(crate) fn set_close_interval_override(&mut self, secs: u64) {
        self.close_interval_secs = Some(secs);
    }
}

impl Default for TestEnv {
    fn default() -> Self {
        Self::new()
    }
}

static SEED_COUNTER: AtomicU64 = AtomicU64::new(0);

fn random_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let count = SEED_COUNTER.fetch_add(1, Ordering::Relaxed);
    nanos ^ count.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::testutils::Ledger;
    use vault::{Vault, VaultClient};

    #[test]
    fn new_twice_produces_independent_environments() {
        let a = TestEnv::new();
        let b = TestEnv::new();
        a.env().ledger().set_sequence_number(12_345);
        assert_ne!(
            a.env().ledger().get().sequence_number,
            b.env().ledger().get().sequence_number
        );
    }

    #[test]
    fn with_seed_is_reproducible_across_runs() {
        let a = TestEnv::with_seed(42);
        let b = TestEnv::with_seed(42);
        assert_eq!(a.seed(), b.seed());
        assert_eq!(a.address(), b.address());
    }

    // --- from_env ------------------------------------------------------------

    fn sdk_env_without_snapshots() -> Env {
        Env::new_with_config(soroban_sdk::testutils::EnvTestConfig {
            capture_snapshot_at_drop: false,
        })
    }

    #[test]
    fn from_env_carries_the_supplied_seed() {
        let wrapped = TestEnv::from_env(&sdk_env_without_snapshots(), 42);
        assert_eq!(wrapped.seed(), 42);
    }

    #[test]
    fn from_env_keeps_ledger_settings_made_before_wrapping() {
        let sdk_env = sdk_env_without_snapshots();
        sdk_env.ledger().set_sequence_number(5_000);
        let wrapped = TestEnv::from_env(&sdk_env, 42);
        assert_eq!(wrapped.sequence(), 5_000);
    }

    #[test]
    fn from_env_exposes_a_vault_registered_before_wrapping() {
        use soroban_sdk::testutils::Address as _;

        let sdk_env = sdk_env_without_snapshots();
        let vault_id = sdk_env.register(Vault, ());
        let owner = Address::generate(&sdk_env);
        VaultClient::new(&sdk_env, &vault_id).initialize(&owner);
        VaultClient::new(&sdk_env, &vault_id).deposit(&250);

        let wrapped = TestEnv::from_env(&sdk_env, 42);
        assert_eq!(VaultClient::new(wrapped.env(), &vault_id).balance(), 250);
    }

    #[test]
    fn from_env_shares_ledger_state_with_the_supplied_environment() {
        let sdk_env = sdk_env_without_snapshots();
        let wrapped = TestEnv::from_env(&sdk_env, 42);
        wrapped.advance_ledgers(10);
        assert_eq!(sdk_env.ledger().sequence(), wrapped.sequence());
    }

    #[test]
    fn from_env_reset_detaches_without_mutating_the_supplied_host() {
        let sdk_env = sdk_env_without_snapshots();
        let mut wrapped = TestEnv::from_env(&sdk_env, 42);
        wrapped.advance_ledgers(10);
        let shared_sequence = sdk_env.ledger().sequence();

        wrapped.reset();
        assert_eq!(sdk_env.ledger().sequence(), shared_sequence);
        assert_eq!(wrapped.sequence(), TestEnv::with_seed(42).sequence());

        // Advancing the detached wrapper no longer reaches the supplied host.
        wrapped.advance_ledgers(5);
        assert_eq!(sdk_env.ledger().sequence(), shared_sequence);
    }

    #[test]
    fn from_env_wraps_a_preconfigured_environment() {
        let sdk_env = Env::new_with_config(soroban_sdk::testutils::EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        let wrapped = TestEnv::from_env(&sdk_env, 42);
        assert_eq!(wrapped.seed(), 42);
    }

    #[test]
    fn from_env_preserves_sdk_state() {
        use soroban_sdk::testutils::Ledger;
        let sdk_env = Env::new_with_config(soroban_sdk::testutils::EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        sdk_env.ledger().set_sequence_number(5_000);
        let wrapped = TestEnv::from_env(&sdk_env, 42);
        assert_eq!(wrapped.env().ledger().get().sequence_number, 5_000);
    }

    #[test]
    fn from_env_reset_detaches_without_mutating_original() {
        let sdk_env = Env::new_with_config(soroban_sdk::testutils::EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        let original_sequence = sdk_env.ledger().get().sequence_number;

        let mut wrapped = TestEnv::from_env(&sdk_env, 42);
        wrapped.advance_ledgers(10);
        wrapped.reset();

        assert_eq!(sdk_env.ledger().get().sequence_number, original_sequence);
    }

    #[test]
    fn addresses_returns_n_distinct_addresses() {
        let env = TestEnv::new();
        let addrs = env.addresses(5);
        assert_eq!(addrs.len(), 5);
        for i in 0..addrs.len() {
            for j in (i + 1)..addrs.len() {
                assert_ne!(addrs[i], addrs[j]);
            }
        }
    }

    // --- named_addresses ---

    #[test]
    fn named_addresses_returns_all_role_names() {
        let env = TestEnv::new();
        let roles = env.named_addresses(&["owner", "auditor", "user"]);
        assert_eq!(roles.len(), 3);
        assert!(roles.contains_key("owner"));
        assert!(roles.contains_key("auditor"));
        assert!(roles.contains_key("user"));
    }

    #[test]
    fn named_addresses_returns_distinct_addresses() {
        let env = TestEnv::new();
        let roles = env.named_addresses(&["owner", "auditor"]);
        assert_ne!(roles["owner"], roles["auditor"]);
    }

    #[test]
    fn named_addresses_preserves_assignment_order_in_iteration() {
        let env = TestEnv::with_seed(42);
        let roles = env.named_addresses(&["zebra", "apple", "monkey"]);
        let keys: Vec<_> = roles.keys().collect();
        assert_eq!(keys, vec!["apple", "monkey", "zebra"]);
    // --- named_addresses ---------------------------------------------------

    #[test]
    fn named_addresses_maps_each_role_to_a_distinct_address() {
        let env = TestEnv::new();
        let roles = env.named_addresses(&["owner", "auditor", "user"]);
        assert_eq!(roles.len(), 3);
        assert_ne!(roles["owner"], roles["auditor"]);
        assert_ne!(roles["auditor"], roles["user"]);
    }

    #[test]
    fn named_addresses_assigns_addresses_in_role_order() {
        let expected = TestEnv::with_seed(42).addresses(2);
        let roles = TestEnv::with_seed(42).named_addresses(&["owner", "auditor"]);
        assert_eq!(roles["owner"], expected[0]);
        assert_eq!(roles["auditor"], expected[1]);
    }

    #[test]
    fn named_addresses_iterates_in_name_order() {
        let env = TestEnv::with_seed(42);
        let roles = env.named_addresses(&["zebra", "apple", "monkey"]);
        let names: Vec<&str> = roles.keys().map(String::as_str).collect();
        assert_eq!(names, vec!["apple", "monkey", "zebra"]);
    }

    #[test]
    fn named_addresses_with_no_roles_is_empty() {
        assert!(TestEnv::new().named_addresses(&[]).is_empty());
    }

    #[test]
    #[should_panic(expected = "duplicate role name")]
    fn named_addresses_panics_on_repeated_names() {
        let env = TestEnv::new();
        env.named_addresses(&["owner", "user", "owner"]);
        TestEnv::new().named_addresses(&["owner", "user", "owner"]);
    }

    #[test]
    #[should_panic(expected = "blank role name")]
    fn named_addresses_panics_on_blank_names() {
        let env = TestEnv::new();
        env.named_addresses(&["owner", "", "user"]);
        TestEnv::new().named_addresses(&["owner", "", "user"]);
    }

    #[test]
    #[should_panic(expected = "blank role name")]
    fn named_addresses_panics_on_whitespace_only_names() {
        TestEnv::new().named_addresses(&["owner", "   "]);
    }

    #[test]
    fn named_addresses_rejects_bad_names_before_generating_any_address() {
        let env = TestEnv::with_seed(42);
        let message = crate::testing::catch_panic(|| {
            env.named_addresses(&["owner", "owner"]);
        });
        assert!(message.contains("duplicate role name"), "got {message:?}");
        // No address was issued by the rejected call, so the next one is the
        // first address of a freshly built environment with the same seed.
        assert_eq!(env.address(), TestEnv::with_seed(42).address());
    }

    // --- clone_config ----------------------------------------------------

    #[test]
    fn clone_config_carries_the_seed() {
        let original = TestEnv::with_seed(42);
        assert_eq!(original.clone_config().seed(), 42);
    }

    #[test]
    fn clone_config_carries_the_close_interval() {
        let original = TestEnv::new().with_ledger_close_interval(2);
        assert_eq!(original.clone_config().ledger_close_interval(), 2);
    }

    #[test]
    fn clone_config_keeps_an_unset_close_interval_unset() {
        let clone = TestEnv::new().clone_config();
        assert_eq!(clone.close_interval_override(), None);
    }

    #[test]
    fn clone_config_does_not_carry_the_clock_position() {
        let original = TestEnv::new();
        original.advance_ledgers(25);
        let pristine = TestEnv::new();

        let clone = original.clone_config();
        assert_eq!(
            (clone.now(), clone.sequence()),
            (pristine.now(), pristine.sequence())
        );
        assert_ne!(clone.sequence(), original.sequence());
    }

    #[test]
    fn clone_config_matches_a_freshly_built_environment() {
        let original = TestEnv::with_seed(42);
        // Consume some addresses so any state leaking into the clone would show.
        original.addresses(3);
        assert_eq!(
            original.clone_config().address(),
            TestEnv::with_seed(42).address()
        );
    }

    #[test]
    fn clone_config_is_isolated_from_the_original() {
        let original = TestEnv::new();
        let clone = original.clone_config();
        let (original_before, clone_before) = (original.sequence(), clone.sequence());

        clone.env().ledger().set_sequence_number(9_000);
        assert_eq!(original.sequence(), original_before);

        original.env().ledger().set_sequence_number(7_000);
        assert_eq!(clone.sequence(), 9_000);
        assert_ne!(clone.sequence(), clone_before);
    }

    #[test]
    fn clone_config_does_not_copy_authorization_mocks() {
        // Setup: original environment with permissive mocks enabled.
        let original = TestEnv::new();
        original.env().mock_all_auths();

        // Clone the configuration: should start with default authorization rules.
        let clone = original.clone_config();

        // Verify the original still has permissive mocks (unchanged).
        // Verify the clone has default authorization rules (not inherited).
        // The two environments should exhibit independent authorization behavior.
        //
        // We demonstrate this by showing that after the clone is created,
        // the original and clone are independent with respect to auth.
        let original_env = original.env();
        let clone_env = clone.env();

        // The clone environment should be a fresh environment without
        // mock_all_auths inherited from the original. Both are now
        // independent instances with their own authorization state.
        let _ = (original_env, clone_env);
        // The original allows every auth-checked call.
        let original = TestEnv::with_seed(7);
        original.env().mock_all_auths();
        let owner = original.address();
        let original_id = original.env().register(Vault, ());
        let original_vault = VaultClient::new(original.env(), &original_id);
        original_vault.initialize(&owner);
        assert!(original_vault.try_deposit_checked(&100).is_ok());
        assert_eq!(original_vault.balance(), 100);

        // The clone starts with default authorization rules, so the same
        // checked call on its own vault is rejected.
        let clone = original.clone_config();
        let clone_owner = clone.address();
        let clone_id = clone.env().register(Vault, ());
        let clone_vault = VaultClient::new(clone.env(), &clone_id);
        clone_vault.initialize(&clone_owner);
        assert!(clone_vault.try_deposit_checked(&100).is_err());
        assert_eq!(clone_vault.balance(), 0);
    }

    #[test]
    fn clone_config_of_a_clone_keeps_the_configuration() {
        let original = TestEnv::with_seed(5).with_ledger_close_interval(3);
        let second = original.clone_config().clone_config();
        assert_eq!(second.seed(), 5);
        assert_eq!(second.ledger_close_interval(), 3);
    }

    #[test]
    fn clone_config_does_not_change_the_original() {
        let original = TestEnv::with_seed(5).with_ledger_close_interval(3);
        original.advance_ledgers(4);
        let (now, sequence) = (original.now(), original.sequence());

        let _ = original.clone_config();
        assert_eq!((original.now(), original.sequence()), (now, sequence));
        assert_eq!(original.seed(), 5);
        assert_eq!(original.ledger_close_interval(), 3);
    }

    // --- reset -------------------------------------------------------------

    #[test]
    fn reset_returns_the_clock_to_the_starting_ledger() {
        let pristine = TestEnv::new();
        let mut env = TestEnv::new();
        env.advance_ledgers(50);
        assert_ne!(env.sequence(), pristine.sequence());

        env.reset();
        assert_eq!(
            (env.now(), env.sequence()),
            (pristine.now(), pristine.sequence())
        );
    }

    #[test]
    fn reset_keeps_the_seed_and_the_close_interval() {
        let mut env = TestEnv::with_seed(42).with_ledger_close_interval(2);
        env.advance_ledgers(10);

        env.reset();
        assert_eq!(env.seed(), 42);
        assert_eq!(env.ledger_close_interval(), 2);
    }

    #[test]
    fn reset_keeps_an_unset_close_interval_unset() {
        let mut env = TestEnv::new();
        env.reset();
        assert_eq!(env.close_interval_override(), None);
    }

    #[test]
    fn reset_issues_addresses_from_the_start_again() {
        let mut env = TestEnv::with_seed(42);
        env.addresses(4);

        env.reset();
        assert_eq!(env.address(), TestEnv::with_seed(42).address());
    }

    #[test]
    fn reset_leaves_earlier_handles_on_the_discarded_environment() {
        let mut env = TestEnv::new();
        env.advance_ledgers(3);
        let (now, sequence) = (env.now(), env.sequence());
        let stale = env.env().clone();

        env.reset();
        // The old handle still observes the old state...
        assert_eq!(stale.ledger().timestamp(), now);
        assert_eq!(stale.ledger().sequence(), sequence);
        // ...while the reset environment does not.
        assert_ne!(env.sequence(), sequence);
    }

    #[test]
    fn reset_environment_is_independent_of_the_discarded_one() {
        let mut env = TestEnv::new();
        let stale = env.env().clone();
        env.reset();

        let stale_before = stale.ledger().sequence();
        env.advance_ledgers(8);
        assert_eq!(stale.ledger().sequence(), stale_before);
    }

    #[test]
    fn reset_on_a_pristine_environment_changes_nothing_observable() {
        let mut env = TestEnv::with_seed(9);
        let (now, sequence) = (env.now(), env.sequence());

        env.reset();
        assert_eq!((env.now(), env.sequence()), (now, sequence));
        assert_eq!(env.seed(), 9);
    }

    #[test]
    fn reset_twice_is_the_same_as_reset_once() {
        let mut env = TestEnv::new().with_ledger_close_interval(4);
        env.advance_ledgers(6);

        env.reset();
        let once = (env.now(), env.sequence(), env.ledger_close_interval());
        env.reset();
        assert_eq!(
            (env.now(), env.sequence(), env.ledger_close_interval()),
            once
        );
    }

    #[test]
    fn reset_environment_is_fully_usable() {
        let mut env = TestEnv::new();
        env.advance_ledgers(2);
        env.reset();

        let before = env.sequence();
        env.advance_ledgers(5);
        assert_eq!(env.sequence(), before + 5);
        assert_ne!(env.address(), env.address());
    }

    #[test]
    fn address_array_supports_destructuring_into_distinct_roles() {
        let env = TestEnv::new();
        let [owner, signer, recipient] = env.address_array();

        assert_ne!(owner, signer);
        assert_ne!(owner, recipient);
        assert_ne!(signer, recipient);
    }

    #[test]
    fn empty_address_array_infers_its_size_without_consuming_addresses() {
        let env = TestEnv::with_seed(42);
        let reference = TestEnv::with_seed(42);
        let empty: [Address; 0] = env.address_array();

        assert!(empty.is_empty());
        assert_eq!(env.address(), reference.address());
    }

    // Run snapshot capture in a child test process: changing the parent's
    // working directory would race unrelated tests running on other threads.
    const SNAPSHOT_CASE_ENV: &str = "SOROBAN_TESTKIT_SNAPSHOT_TEST_CASE";

    struct SnapshotDirectory(std::path::PathBuf);

    impl Drop for SnapshotDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn snapshot_file_count(path: &std::path::Path) -> usize {
        if !path.exists() {
            return 0;
        }
        std::fs::read_dir(path)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    snapshot_file_count(&path)
                } else if path.extension().is_some_and(|extension| extension == "json") {
                    assert!(std::fs::metadata(&path).unwrap().len() > 0);
                    1
                } else {
                    0
                }
            })
            .sum()
    }

    fn populate_snapshot(env: &TestEnv) {
        let token = env.token();
        token.mint_raw(&env.address(), 1);
    }

    #[test]
    fn snapshot_capture_is_opt_in_and_preserved_by_reset_and_config_cloning() {
        let cases = [
            ("default", 0),
            ("seeded-default", 0),
            ("enabled", 1),
            ("seeded-enabled", 1),
            ("reset-default", 0),
            ("reset-enabled", 2),
            ("clone-default", 0),
            ("clone-enabled", 2),
        ];
        for (case, expected_files) in cases {
            let directory = SnapshotDirectory(std::env::temp_dir().join(format!(
                "soroban-testkit-snapshots-{}-{}",
                std::process::id(),
                random_seed()
            )));
            std::fs::create_dir(&directory.0).unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "core::env::tests::snapshot_capture_child",
                    "--nocapture",
                ])
                .env(SNAPSHOT_CASE_ENV, case)
                .current_dir(&directory.0)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{case}: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                snapshot_file_count(&directory.0.join("test_snapshots")),
                expected_files,
                "{case}"
            );
        }
    }

    #[test]
    fn snapshot_capture_child() {
        let Ok(case) = std::env::var(SNAPSHOT_CASE_ENV) else {
            return;
        };
        let capture_snapshot_at_drop = case.ends_with("enabled");
        let config = EnvTestConfig {
            capture_snapshot_at_drop,
        };
        let mut env = if case == "seeded-default" {
            TestEnv::with_seed(42)
        } else if case.starts_with("seeded") {
            TestEnv::with_seed_and_config(42, config)
        } else if capture_snapshot_at_drop {
            TestEnv::with_config(config)
        } else {
            TestEnv::new()
        };
        populate_snapshot(&env);
        if case.starts_with("reset") {
            env.reset();
            populate_snapshot(&env);
        } else if case.starts_with("clone") {
            let clone = env.clone_config();
            populate_snapshot(&clone);
        }
        // All token/address handles have left scope; this drops the last SDK
        // handle and triggers capture only for an opted-in environment.
        drop(env);
    }
}
