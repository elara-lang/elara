use crate::value::Value;

use super::{MathContext, MathError, MathModule};

pub(super) const DEFAULT_RANDOM_SEED: u64 = 0x9E37_79B9_7F4A_7C15;
const TWO_POW_53: f64 = 9_007_199_254_740_992.0;

#[derive(Debug, Clone)]
pub(super) struct Xoshiro256ss {
    state: [u64; 4],
}

impl Xoshiro256ss {
    pub(super) fn from_seed(seed: u64) -> Self {
        let mut split = seed;
        Self {
            state: [
                splitmix64(&mut split),
                splitmix64(&mut split),
                splitmix64(&mut split),
                splitmix64(&mut split),
            ],
        }
    }

    fn next(&mut self) -> u64 {
        let result = self.state[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.state[1] << 17;
        self.state[2] ^= self.state[0];
        self.state[3] ^= self.state[1];
        self.state[1] ^= self.state[2];
        self.state[0] ^= self.state[3];
        self.state[2] ^= t;
        self.state[3] = self.state[3].rotate_left(45);
        result
    }

    fn uniform_below(&mut self, bound: u64) -> u64 {
        if bound == 1 {
            let _ = self.next();
            return 0;
        }
        let limit = (u64::MAX / bound) * bound;
        loop {
            let value = self.next();
            if value < limit {
                return value % bound;
            }
        }
    }
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

impl MathModule {
    pub fn random(
        &mut self,
        context: &mut MathContext<'_>,
        args: &[Value],
    ) -> Result<Value, MathError> {
        if args.len() > 2 {
            return Err(MathError::runtime(
                "math.random expects 0, 1 or 2 arguments",
            ));
        }
        if args.is_empty() {
            let bits = self.rng.next() >> 11;
            return Ok(Value::from_f64(bits as f64 / TWO_POW_53));
        }
        if args.len() == 1 {
            if !args[0].is_int() {
                return Err(MathError::runtime(
                    "math.random expects a positive integer bound",
                ));
            }
            let bound = args[0].to_i64().unwrap_or(0);
            if bound <= 0 {
                return Err(MathError::runtime(
                    "math.random expects a positive integer bound",
                ));
            }
            let offset = self.rng.uniform_below(bound as u64);
            return context.int_value(offset as i64);
        }
        if !args[0].is_int() || !args[1].is_int() {
            return Err(MathError::runtime("math.random requires lo < hi"));
        }
        let lo = args[0].to_i64().unwrap_or(0);
        let hi = args[1].to_i64().unwrap_or(0);
        if lo >= hi {
            return Err(MathError::runtime("math.random requires lo < hi"));
        }
        let width = (hi as i128 - lo as i128) as u64;
        let offset = self.rng.uniform_below(width);
        let result = (lo as i128 + offset as i128) as i64;
        context.int_value(result)
    }

    pub fn randomseed(&mut self, args: &[Value]) -> Result<Value, MathError> {
        Self::check_arity("randomseed", args, 1)?;
        if !args[0].is_int() {
            return Err(MathError::runtime("math.randomseed expects an int"));
        }
        let seed = args[0].to_i64().unwrap_or(0) as u64;
        self.rng = Xoshiro256ss::from_seed(seed);
        Ok(Value::NIL)
    }
}
