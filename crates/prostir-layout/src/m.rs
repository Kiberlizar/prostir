//! Float functions that give the same bits on every C library, operating system and CPU
//! architecture. `f32::sin` and the like call the C library of the system the
//! program runs on (glibc, Bionic, musl), and those differ in the last bits between
//! versions: glibc 2.43 rounds `atan2f`, `asinf` and `acosf` correctly, 2.39 does not.
//! One rounding of a number at a near tie goes another way, and the random desks of
//! the tests, or the layout the PC and the headset must agree on, go another way from
//! there. These call the pure Rust `libm` instead, the same code everywhere, and
//! `glam` is built with its `libm` feature for the same reason
//! (`Quat::from_axis_angle`).
//!
//! One CPU architecture against another is made equal by `glam`'s `scalar-math`
//! feature: its SSE2 (x86) and NEON (ARM) backends differ in `Quat::normalize`, `dot`,
//! `length`, `lerp` and `slerp`, and since `glam` 0.33.8 NEON (and x86 built with the
//! `fma` target feature) fuses the multiply and add of `Quat * Quat`, `Quat * Vec3` and
//! `cross`. With `scalar-math` every type is plain `f32` fields and every operation
//! rounds each multiplication and addition on its own; Rust never fuses them unasked
//! (`mul_add` does, the same everywhere), so a build for another CPU, or with
//! `-C target-cpu=native`, gives the same bits.
//!
//! The functions are free functions, not methods: a method of a trait would lose to
//! `f32::sin`, which a type always has, and clippy's `disallowed_methods` (the
//! `clippy.toml` of the crates that take the layout's numbers) refuses those, so a
//! call to the system's cannot come back by mistake. Each takes an `f32` or an `f64`.
//!
//! What stays as it is is exact in IEEE 754 everywhere: `+ - * /`, `sqrt`,
//! `abs`, `floor`, `ceil`, `round`, `trunc`, `min`, `max`, `clamp`, `mul_add`,
//! `to_degrees`, `to_radians` (one multiplication). `powi` is here, not `f32::powi`:
//! the system's precision is "unspecified", and a constant exponent can be worked out
//! by the compiler another way than at run time.

/// An `f32` or an `f64`, for the functions of this module to take either. Not to be
/// called as methods (see above): the functions are the way in.
pub trait Float: Copy + sealed::Sealed {
    #[doc(hidden)]
    fn sin(self) -> Self;
    #[doc(hidden)]
    fn cos(self) -> Self;
    #[doc(hidden)]
    fn tan(self) -> Self;
    #[doc(hidden)]
    fn asin(self) -> Self;
    #[doc(hidden)]
    fn acos(self) -> Self;
    #[doc(hidden)]
    fn atan(self) -> Self;
    #[doc(hidden)]
    fn atan2(self, x: Self) -> Self;
    #[doc(hidden)]
    fn exp(self) -> Self;
    #[doc(hidden)]
    fn ln(self) -> Self;
    #[doc(hidden)]
    fn powf(self, n: Self) -> Self;
    #[doc(hidden)]
    fn hypot(self, y: Self) -> Self;
    #[doc(hidden)]
    fn sin_cos(self) -> (Self, Self);
    #[doc(hidden)]
    fn powi(self, n: i32) -> Self;
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for f32 {}
    impl Sealed for f64 {}
}

macro_rules! float {
    ($t:ty: $sin:ident $cos:ident $tan:ident $asin:ident $acos:ident $atan:ident $atan2:ident
     $exp:ident $ln:ident $pow:ident $hypot:ident $sincos:ident) => {
        impl Float for $t {
            fn sin(self) -> Self {
                libm::$sin(self)
            }
            fn cos(self) -> Self {
                libm::$cos(self)
            }
            fn tan(self) -> Self {
                libm::$tan(self)
            }
            fn asin(self) -> Self {
                libm::$asin(self)
            }
            fn acos(self) -> Self {
                libm::$acos(self)
            }
            fn atan(self) -> Self {
                libm::$atan(self)
            }
            fn atan2(self, x: Self) -> Self {
                libm::$atan2(self, x)
            }
            fn exp(self) -> Self {
                libm::$exp(self)
            }
            fn ln(self) -> Self {
                libm::$ln(self)
            }
            fn powf(self, n: Self) -> Self {
                libm::$pow(self, n)
            }
            fn hypot(self, y: Self) -> Self {
                libm::$hypot(self, y)
            }
            fn sin_cos(self) -> (Self, Self) {
                libm::$sincos(self)
            }
            fn powi(self, n: i32) -> Self {
                // Square and multiply, as every runtime does it, but written out here.
                let (mut base, mut rest, mut result) = (self, n.unsigned_abs(), 1.0);
                while rest > 0 {
                    if rest & 1 == 1 {
                        result *= base;
                    }
                    rest >>= 1;
                    if rest > 0 {
                        base *= base;
                    }
                }
                if n < 0 { 1.0 / result } else { result }
            }
        }
    };
}

float!(f32: sinf cosf tanf asinf acosf atanf atan2f expf logf powf hypotf sincosf);
float!(f64: sin cos tan asin acos atan atan2 exp log pow hypot sincos);

/// The sine of `x` radians.
#[inline]
pub fn sin<T: Float>(x: T) -> T {
    x.sin()
}

/// The cosine of `x` radians.
#[inline]
pub fn cos<T: Float>(x: T) -> T {
    x.cos()
}

/// The tangent of `x` radians.
#[inline]
pub fn tan<T: Float>(x: T) -> T {
    x.tan()
}

/// The arcsine of `x`, in radians (NaN outside -1 to 1).
#[inline]
pub fn asin<T: Float>(x: T) -> T {
    x.asin()
}

/// The arccosine of `x`, in radians (NaN outside -1 to 1).
#[inline]
pub fn acos<T: Float>(x: T) -> T {
    x.acos()
}

/// The arctangent of `x`, in radians.
#[inline]
pub fn atan<T: Float>(x: T) -> T {
    x.atan()
}

/// The angle of the point (`x`, `y`) from the x axis, in radians: `atan2(y, x)`, as
/// `y.atan2(x)` is.
#[inline]
pub fn atan2<T: Float>(y: T, x: T) -> T {
    y.atan2(x)
}

/// e to the power of `x`.
#[inline]
pub fn exp<T: Float>(x: T) -> T {
    x.exp()
}

/// The natural logarithm of `x`.
#[inline]
pub fn ln<T: Float>(x: T) -> T {
    x.ln()
}

/// `x` to the power of `n`.
#[inline]
pub fn powf<T: Float>(x: T, n: T) -> T {
    x.powf(n)
}

/// `x` to the power of the whole number `n`, by square and multiply.
#[inline]
pub fn powi<T: Float>(x: T, n: i32) -> T {
    x.powi(n)
}

/// The length of the hypotenuse of a right triangle with sides `x` and `y`.
#[inline]
pub fn hypot<T: Float>(x: T, y: T) -> T {
    x.hypot(y)
}

/// The sine and the cosine of `x` radians, as `(sin(x), cos(x))`.
#[inline]
pub fn sin_cos<T: Float>(x: T) -> (T, T) {
    x.sin_cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sweep of arguments: small and large, both signs, near the poles and the
    /// quarter turns, and a run of an irregular step.
    fn arguments() -> Vec<f64> {
        let mut xs = vec![
            0.0,
            -0.0,
            1e-8,
            0.5,
            1.0,
            std::f64::consts::FRAC_PI_2,
            std::f64::consts::PI,
            f64::from(std::f32::consts::FRAC_PI_2),
            f64::from(std::f32::consts::PI),
            100.0,
            1e6,
            -2.5,
        ];
        let mut x = 0.013_f64;
        while x < 40.0 {
            xs.push(x);
            xs.push(-x * 0.77);
            x *= 1.137;
        }
        xs
    }

    #[test]
    fn sin_cos_is_the_sin_and_the_cos() {
        for x in arguments() {
            let (s, c) = sin_cos(x);
            assert_eq!(
                (s.to_bits(), c.to_bits()),
                (sin(x).to_bits(), cos(x).to_bits())
            );
            let x = x as f32;
            let (s, c) = sin_cos(x);
            assert_eq!(
                (s.to_bits(), c.to_bits()),
                (sin(x).to_bits(), cos(x).to_bits())
            );
        }
    }

    /// FNV-1a over the bits of every result of a function on the sweep.
    fn checksum(results: impl Iterator<Item = u64>) -> u64 {
        results.fold(0xcbf2_9ce4_8422_2325, |h, bits| {
            (h ^ bits).wrapping_mul(0x0100_0000_01b3)
        })
    }

    /// Every function on the sweep, a checksum of all its results, for f32 and for f64.
    /// The arguments of `asin` and `acos` are the fractions of the sweep (exact), the
    /// others get the sweep as it is, or its absolute value where the function needs it.
    fn sweeps() -> Vec<(&'static str, u64)> {
        let xs = arguments();
        let f32s =
            |f: fn(f32) -> f32| checksum(xs.iter().map(|&x| u64::from(f(x as f32).to_bits())));
        let f64s = |f: fn(f64) -> f64| checksum(xs.iter().map(|&x| f(x).to_bits()));
        vec![
            ("sin f32", f32s(sin)),
            ("cos f32", f32s(cos)),
            ("tan f32", f32s(tan)),
            ("asin f32", f32s(|x| asin(x.fract()))),
            ("acos f32", f32s(|x| acos(x.fract()))),
            ("atan f32", f32s(atan)),
            ("atan2 f32", f32s(|x| atan2(x, 0.3))),
            ("atan2 f32, x negative", f32s(|x| atan2(1.7, x))),
            ("exp f32", f32s(|x| exp(x.clamp(-30.0, 30.0)))),
            ("ln f32", f32s(|x| ln(x.abs() + 1e-3))),
            ("powf f32", f32s(|x| powf(x.abs(), 0.37))),
            ("hypot f32", f32s(|x| hypot(x, 1.5))),
            ("sin f64", f64s(sin)),
            ("cos f64", f64s(cos)),
            ("tan f64", f64s(tan)),
            ("asin f64", f64s(|x| asin(x.fract()))),
            ("acos f64", f64s(|x| acos(x.fract()))),
            ("atan f64", f64s(atan)),
            ("atan2 f64", f64s(|x| atan2(x, 0.3))),
            ("atan2 f64, x negative", f64s(|x| atan2(1.7, x))),
            ("exp f64", f64s(|x| exp(x.clamp(-30.0, 30.0)))),
            ("ln f64", f64s(|x| ln(x.abs() + 1e-3))),
            ("powf f64", f64s(|x| powf(x.abs(), 0.37))),
            ("hypot f64", f64s(|x| hypot(x, 1.5))),
        ]
    }

    /// The results of every function over a sweep of arguments, to the last bit: a
    /// libm of another version, or a build that rounds another way, fails here on
    /// whatever system the tests run. (The libm crate is pinned to the exact version
    /// these were made with; another one is a change of its own that makes them again.)
    #[test]
    fn results_over_a_sweep_to_the_last_bit() {
        const PINNED: &[(&str, u64)] = &[
            ("sin f32", 0x6f83_c9d0_e52c_7a01),
            ("cos f32", 0x362e_fa54_415d_42a4),
            ("tan f32", 0xb59e_60f5_88a6_4ed8),
            ("asin f32", 0x880d_8f3b_798a_0276),
            ("acos f32", 0x44a0_76d2_952c_aeca),
            ("atan f32", 0x8587_18b7_1e20_b07c),
            ("atan2 f32", 0xe9ec_fb26_0e0c_7ce4),
            ("atan2 f32, x negative", 0x3983_f22c_fe43_8a36),
            ("exp f32", 0x89da_67e0_2a32_7dd8),
            ("ln f32", 0x6a7c_32a2_e6c1_d206),
            ("powf f32", 0x677f_99d0_642c_525b),
            ("hypot f32", 0x25a5_eb44_5b14_672e),
            ("sin f64", 0x4079_3dee_04a3_bb13),
            ("cos f64", 0x742a_1f87_c600_64ac),
            ("tan f64", 0x35dc_4750_f1c8_5695),
            ("asin f64", 0xb6af_dc32_c8bd_dc41),
            ("acos f64", 0x0dc3_70f3_02c9_9cb3),
            ("atan f64", 0x2b4c_5cb9_cbee_349d),
            ("atan2 f64", 0x5ee7_91b4_04dd_be0d),
            ("atan2 f64, x negative", 0x2cbc_f94b_1911_fc7e),
            ("exp f64", 0x8d8f_44d0_24a5_c216),
            ("ln f64", 0xf6d5_a97e_d78c_5e50),
            ("powf f64", 0x32a6_40bc_3e20_2713),
            ("hypot f64", 0xc096_fe7e_1965_7f6c),
        ];
        let got = sweeps();
        let wrong: Vec<String> = got
            .iter()
            .filter(|(name, sum)| PINNED.iter().all(|p| p != &(*name, *sum)))
            .map(|(name, sum)| format!("(\"{name}\", 0x{sum:016x}),"))
            .collect();
        assert!(
            wrong.is_empty() && got.len() == PINNED.len(),
            "\n{}",
            wrong.join("\n")
        );
    }

    /// Results worked out once, to the last bit: a library or a build that rounds
    /// another way fails here, on whatever system the tests run.
    #[test]
    fn results_to_the_last_bit() {
        let f32s = [
            (sin(0.7_f32), 0x3f24_eb73_u32),
            (cos(0.7_f32), 0x3f43_ccb3),
            (tan(1.2_f32), 0x4024_9e23),
            (asin(0.3_f32), 0x3e9c_00ad),
            (acos(0.3_f32), 0x3fa2_0faf),
            (atan(2.5_f32), 0x3f98_5b6c),
            (atan2(-1.3_f32, 0.4), 0xbfa2_daa4),
            (exp(1.7_f32), 0x40af_2a94),
            (ln(12.5_f32), 0x4021_a58a),
            (powf(1.9_f32, 2.3), 0x408c_0ccf),
            (hypot(3.1_f32, 0.2), 0x4046_cffe),
        ];
        for (n, (got, bits)) in f32s.into_iter().enumerate() {
            assert_eq!(got.to_bits(), bits, "f32 {n}: {got}");
        }
        let f64s = [
            (sin(0.7_f64), 0x3fe4_9d6e_6946_19b8_u64),
            (cos(0.7_f64), 0x3fe8_7996_529f_9d93),
            (atan2(-1.3_f64, 0.4), 0xbff4_5b54_8373_51a0),
            (asin(0.3_f64), 0x3fd3_8015_9e14_f6ff),
            (exp(1.7_f64), 0x4015_e552_770d_f8a6),
        ];
        for (n, (got, bits)) in f64s.into_iter().enumerate() {
            assert_eq!(got.to_bits(), bits, "f64 {n}: {got}");
        }
    }

    #[test]
    fn powi_is_the_products() {
        for x in arguments().into_iter().filter(|x| x.abs() < 50.0) {
            let f = x as f32;
            assert_eq!(powi(x, 0).to_bits(), 1.0_f64.to_bits());
            assert_eq!(powi(x, 1).to_bits(), x.to_bits());
            assert_eq!(powi(x, 2).to_bits(), (x * x).to_bits());
            assert_eq!(powi(f, 2).to_bits(), (f * f).to_bits());
            assert_eq!(powi(f, 3).to_bits(), (f * f * f).to_bits());
            assert_eq!(powi(x, 4).to_bits(), ((x * x) * (x * x)).to_bits());
            assert_eq!(powi(f, -2).to_bits(), (1.0 / (f * f)).to_bits());
        }
        let x = 1.01_f32;
        let (x2, x4) = (x * x, (x * x) * (x * x));
        assert_eq!(powi(x, 7).to_bits(), ((x * x2) * x4).to_bits());
    }
}
