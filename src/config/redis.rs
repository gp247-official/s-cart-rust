use laravel::config::redis::Redis;
use laravel::config::{self, Env};
use laravel::time::ToSpan;

#[config::section]
fn redis(env: &Env) -> Redis {
    let mut redis = Redis::from_env(env);

    // Redis only holds copies here: when it hangs, reading the database again beats making a visitor wait. The framework
    // connects up to four times before it gives up, so the time to connect counts more than once...
    if let Some(cache) = redis.connections.get_mut("cache") {
        cache.connect_timeout = 200.milliseconds().into();
        cache.response_timeout = Some(500.milliseconds().into());
    }

    redis
}
