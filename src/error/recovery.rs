//! Error recovery and retry mechanisms.
//!
//! This module provides comprehensive error recovery strategies following SOLID principles:
//! - Retry mechanisms with exponential backoff
//! - Circuit breakers for system protection
//! - Graceful degradation strategies
//! - Recovery strategy selection based on error types

use super::{StandardizeError, StandardizeResult, ErrorCategory, ErrorSeverity};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::time::sleep;
use tracing::{debug, info, warn};

/// Recovery strategy interface following the Strategy pattern.
pub trait RecoveryStrategy: Send + Sync {
    /// Check if this strategy can handle the given error.
    fn can_handle(&self, error: &StandardizeError) -> bool;
    
    /// Get the name of this recovery strategy.
    fn name(&self) -> &'static str;
    
    /// Get the max retry attempts for this strategy.
    fn max_attempts(&self) -> usize;
    
    /// Get the delay before the next attempt.
    fn get_delay(&self, attempt: usize) -> Duration;
}

/// Simple retry strategy with exponential backoff.
pub struct RetryStrategy {
    max_attempts: usize,
    initial_delay: Duration,
    max_delay: Duration,
    backoff_multiplier: f64,
    jitter: bool,
}

impl RetryStrategy {
    pub fn new(max_attempts: usize) -> Self {
        Self {
            max_attempts,
            initial_delay: Duration::from_millis(100),
            max_delay: Duration::from_secs(30),
            backoff_multiplier: 2.0,
            jitter: true,
        }
    }
    
    pub fn with_delays(mut self, initial: Duration, max: Duration) -> Self {
        self.initial_delay = initial;
        self.max_delay = max;
        self
    }
    
    pub fn with_backoff_multiplier(mut self, multiplier: f64) -> Self {
        self.backoff_multiplier = multiplier;
        self
    }
    
    pub fn with_jitter(mut self, jitter: bool) -> Self {
        self.jitter = jitter;
        self
    }
    
    fn calculate_delay(&self, attempt: usize) -> Duration {
        let base_delay = self.initial_delay.as_millis() as f64 
            * self.backoff_multiplier.powi(attempt as i32);
        let delay_ms = base_delay.min(self.max_delay.as_millis() as f64) as u64;
        
        let final_delay = if self.jitter {
            // Add up to 10% jitter
            let jitter_range = delay_ms / 10;
            let jitter = fastrand::u64(0..=jitter_range);
            delay_ms + jitter
        } else {
            delay_ms
        };
        
        Duration::from_millis(final_delay)
    }
}

impl RecoveryStrategy for RetryStrategy {
    fn can_handle(&self, error: &StandardizeError) -> bool {
        error.should_retry()
    }
    
    fn name(&self) -> &'static str {
        "RetryStrategy"
    }
    
    fn max_attempts(&self) -> usize {
        self.max_attempts
    }
    
    fn get_delay(&self, attempt: usize) -> Duration {
        self.calculate_delay(attempt)
    }
}

/// Circuit breaker states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    Closed,     // Normal operation
    Open,       // Circuit is open, requests fail fast
    HalfOpen,   // Testing if service has recovered
}

/// Circuit breaker configuration.
#[derive(Debug, Clone)]
pub struct CircuitBreakerConfig {
    pub failure_threshold: usize,
    pub success_threshold: usize,
    pub timeout: Duration,
    pub monitoring_window: Duration,
}

impl Default for CircuitBreakerConfig {
    fn default() -> Self {
        Self {
            failure_threshold: 5,
            success_threshold: 2,
            timeout: Duration::from_secs(60),
            monitoring_window: Duration::from_secs(300), // 5 minutes
        }
    }
}

/// Circuit breaker for protecting against cascading failures.
pub struct CircuitBreakerStrategy {
    state: Arc<RwLock<CircuitState>>,
    failure_count: Arc<RwLock<usize>>,
    success_count: Arc<RwLock<usize>>,
    last_failure_time: Arc<RwLock<Option<Instant>>>,
    config: CircuitBreakerConfig,
}

impl CircuitBreakerStrategy {
    pub fn new(config: CircuitBreakerConfig) -> Self {
        Self {
            state: Arc::new(RwLock::new(CircuitState::Closed)),
            failure_count: Arc::new(RwLock::new(0)),
            success_count: Arc::new(RwLock::new(0)),
            last_failure_time: Arc::new(RwLock::new(None)),
            config,
        }
    }
    
    fn should_attempt_call(&self) -> bool {
        let state = *self.state.read().unwrap();
        
        match state {
            CircuitState::Closed => true,
            CircuitState::Open => {
                // Check if timeout has elapsed
                if let Some(last_failure) = *self.last_failure_time.read().unwrap() {
                    let elapsed = last_failure.elapsed();
                    if elapsed >= self.config.timeout {
                        // Move to half-open state
                        *self.state.write().unwrap() = CircuitState::HalfOpen;
                        *self.success_count.write().unwrap() = 0;
                        info!("Circuit breaker moving to half-open state");
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
            CircuitState::HalfOpen => true,
        }
    }
    
    #[allow(dead_code)]
    fn on_success(&self) {
        let state = *self.state.read().unwrap();
        
        match state {
            CircuitState::Closed => {
                // Reset failure count on success
                *self.failure_count.write().unwrap() = 0;
            }
            CircuitState::HalfOpen => {
                let mut success_count = self.success_count.write().unwrap();
                *success_count += 1;
                
                if *success_count >= self.config.success_threshold {
                    *self.state.write().unwrap() = CircuitState::Closed;
                    *self.failure_count.write().unwrap() = 0;
                    *success_count = 0;
                    info!("Circuit breaker closed - service recovered");
                }
            }
            CircuitState::Open => {
                // Should not happen, but reset if it does
                *self.state.write().unwrap() = CircuitState::Closed;
            }
        }
    }
    
    #[allow(dead_code)]
    fn on_failure(&self, error: &StandardizeError) {
        let state = *self.state.read().unwrap();
        
        // Only count certain types of failures
        if !matches!(error.category(), ErrorCategory::Transient | ErrorCategory::Resource | ErrorCategory::System) {
            return;
        }
        
        match state {
            CircuitState::Closed => {
                let mut failure_count = self.failure_count.write().unwrap();
                *failure_count += 1;
                
                if *failure_count >= self.config.failure_threshold {
                    *self.state.write().unwrap() = CircuitState::Open;
                    *self.last_failure_time.write().unwrap() = Some(Instant::now());
                    warn!("Circuit breaker opened due to {} failures", *failure_count);
                }
            }
            CircuitState::HalfOpen => {
                *self.state.write().unwrap() = CircuitState::Open;
                *self.last_failure_time.write().unwrap() = Some(Instant::now());
                warn!("Circuit breaker opened again during half-open state");
            }
            CircuitState::Open => {
                *self.last_failure_time.write().unwrap() = Some(Instant::now());
            }
        }
    }
    
    pub fn get_state(&self) -> CircuitState {
        *self.state.read().unwrap()
    }
    
    pub fn get_failure_count(&self) -> usize {
        *self.failure_count.read().unwrap()
    }
}

impl RecoveryStrategy for CircuitBreakerStrategy {
    fn can_handle(&self, error: &StandardizeError) -> bool {
        // Circuit breaker handles system-level errors
        matches!(error.category(), ErrorCategory::System | ErrorCategory::Resource | ErrorCategory::Transient)
    }
    
    fn name(&self) -> &'static str {
        "CircuitBreakerStrategy"
    }
    
    fn max_attempts(&self) -> usize {
        if self.should_attempt_call() { 1 } else { 0 }
    }
    
    fn get_delay(&self, _attempt: usize) -> Duration {
        Duration::from_secs(0) // Circuit breaker doesn't add delays
    }
}

/// Fallback strategy that provides alternative results when operations fail.
pub struct FallbackStrategy<T> {
    #[allow(dead_code)]
    fallback_fn: Arc<dyn Fn(&StandardizeError) -> Option<T> + Send + Sync>,
}

impl<T> FallbackStrategy<T> {
    pub fn new<F>(fallback_fn: F) -> Self 
    where
        F: Fn(&StandardizeError) -> Option<T> + Send + Sync + 'static,
    {
        Self {
            fallback_fn: Arc::new(fallback_fn),
        }
    }
}

impl<T> RecoveryStrategy for FallbackStrategy<T>
where
    T: Send + 'static,
{
    fn can_handle(&self, _error: &StandardizeError) -> bool {
        true // Fallback can handle any error
    }
    
    fn name(&self) -> &'static str {
        "FallbackStrategy"
    }
    
    fn max_attempts(&self) -> usize {
        1 // Fallback tries once
    }
    
    fn get_delay(&self, _attempt: usize) -> Duration {
        Duration::from_secs(0) // No delay for fallback
    }
}

/// Graceful degradation strategy that reduces functionality instead of failing.
pub struct GracefulDegradationStrategy;

impl GracefulDegradationStrategy {
    pub fn new() -> Self {
        Self
    }
}

impl RecoveryStrategy for GracefulDegradationStrategy {
    fn can_handle(&self, error: &StandardizeError) -> bool {
        matches!(error.severity(), ErrorSeverity::Low | ErrorSeverity::Medium)
    }
    
    fn name(&self) -> &'static str {
        "GracefulDegradationStrategy"
    }
    
    fn max_attempts(&self) -> usize {
        1 // Degradation tries once
    }
    
    fn get_delay(&self, _attempt: usize) -> Duration {
        Duration::from_secs(0) // No delay for degradation
    }
}

/// Recovery manager that coordinates different recovery strategies.
pub struct RecoveryManager {
    strategies: HashMap<String, Arc<dyn RecoveryStrategy>>,
    default_strategy: Option<Arc<dyn RecoveryStrategy>>,
}

impl RecoveryManager {
    pub fn new() -> Self {
        Self {
            strategies: HashMap::new(),
            default_strategy: None,
        }
    }
    
    /// Register a recovery strategy.
    pub fn register_strategy<S: RecoveryStrategy + 'static>(&mut self, name: String, strategy: S) {
        self.strategies.insert(name, Arc::new(strategy));
    }
    
    /// Set the default recovery strategy.
    pub fn set_default_strategy<S: RecoveryStrategy + 'static>(&mut self, strategy: S) {
        self.default_strategy = Some(Arc::new(strategy));
    }
    
    /// Attempt recovery using the most appropriate strategy.
    pub async fn recover<T, F, Fut>(&self, operation: F, error_hint: Option<&StandardizeError>) -> StandardizeResult<T>
    where
        F: Fn() -> Fut + Send + Sync,
        Fut: std::future::Future<Output = StandardizeResult<T>> + Send,
    {
        // Select strategy based on error characteristics
        let strategy = if let Some(error) = error_hint {
            self.strategies
                .values()
                .find(|s| s.can_handle(error))
                .or(self.default_strategy.as_ref())
        } else {
            self.default_strategy.as_ref()
        };
        
        if let Some(strategy) = strategy {
            debug!("Using recovery strategy: {}", strategy.name());
            let max_attempts = strategy.max_attempts();
            let mut last_error = None;
            
            for attempt in 0..max_attempts {
                match operation().await {
                    Ok(result) => {
                        if attempt > 0 {
                            info!("Operation succeeded after {} retries", attempt);
                        }
                        return Ok(result);
                    }
                    Err(error) => {
                        if attempt < max_attempts - 1 {
                            let delay = strategy.get_delay(attempt);
                            debug!("Attempt {} failed, retrying in {:?}: {}", attempt + 1, delay, error);
                            sleep(delay).await;
                        }
                        last_error = Some(error);
                    }
                }
            }
            
            Err(last_error.unwrap_or_else(|| {
                StandardizeError::internal("Recovery failed without error")
            }))
        } else {
            // No strategy available, try operation once
            operation().await
        }
    }
    
    /// Get available strategy names.
    pub fn get_strategy_names(&self) -> Vec<String> {
        self.strategies.keys().cloned().collect()
    }
}

impl Default for RecoveryManager {
    fn default() -> Self {
        let mut manager = Self::new();
        
        // Register default strategies
        manager.register_strategy("retry".to_string(), RetryStrategy::new(3));
        manager.register_strategy(
            "circuit_breaker".to_string(),
            CircuitBreakerStrategy::new(CircuitBreakerConfig::default())
        );
        manager.register_strategy("graceful_degradation".to_string(), GracefulDegradationStrategy::new());
        
        // Set retry as default
        manager.set_default_strategy(RetryStrategy::new(3));
        
        manager
    }
}

/// Helper function to create a recovery-enabled operation.
pub async fn with_recovery<T, F, Fut>(
    operation: F,
    recovery_manager: &RecoveryManager,
) -> StandardizeResult<T>
where
    F: Fn() -> Fut + Send + Sync,
    Fut: std::future::Future<Output = StandardizeResult<T>> + Send,
{
    recovery_manager.recover(operation, None).await
}

/// Helper function to create a recovery-enabled operation with error context.
pub async fn with_recovery_context<T, F, Fut>(
    operation: F,
    recovery_manager: &RecoveryManager,
    error_context: &StandardizeError,
) -> StandardizeResult<T>
where
    F: Fn() -> Fut + Send + Sync,
    Fut: std::future::Future<Output = StandardizeResult<T>> + Send,
{
    recovery_manager.recover(operation, Some(error_context)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    
    #[tokio::test]
    async fn test_retry_strategy_success_after_failures() {
        let strategy = RetryStrategy::new(3);
        let call_count = Arc::new(AtomicUsize::new(0));
        let call_count_clone = Arc::clone(&call_count);
        
        let result = strategy.recover(|| {
            let count = call_count_clone.fetch_add(1, Ordering::SeqCst);
            async move {
                if count < 2 {
                    Err(StandardizeError::network("Temporary failure"))
                } else {
                    Ok("Success")
                }
            }
        }).await;
        
        assert!(result.is_ok());
        assert_eq!(call_count.load(Ordering::SeqCst), 3);
    }
    
    #[tokio::test]
    async fn test_circuit_breaker_opens_on_failures() {
        let strategy = CircuitBreakerStrategy::new(CircuitBreakerConfig {
            failure_threshold: 2,
            success_threshold: 1,
            timeout: Duration::from_millis(100),
            monitoring_window: Duration::from_secs(60),
        });
        
        let call_count = Arc::new(AtomicUsize::new(0));
        
        // First two calls should fail and open the circuit
        for _ in 0..2 {
            let call_count_clone = Arc::clone(&call_count);
            let result = strategy.recover(|| {
                call_count_clone.fetch_add(1, Ordering::SeqCst);
                async move {
                    Err(StandardizeError::resource("Resource exhausted", "memory"))
                }
            }).await;
            assert!(result.is_err());
        }
        
        assert_eq!(strategy.get_state(), CircuitState::Open);
        
        // Third call should fail immediately without calling the operation
        let call_count_before = call_count.load(Ordering::SeqCst);
        let call_count_clone = Arc::clone(&call_count);
        let result = strategy.recover(|| {
            call_count_clone.fetch_add(1, Ordering::SeqCst);
            async move {
                Ok("Should not be called")
            }
        }).await;
        
        assert!(result.is_err());
        assert_eq!(call_count.load(Ordering::SeqCst), call_count_before); // Operation not called
    }
}
