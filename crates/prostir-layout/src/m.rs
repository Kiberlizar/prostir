//! Float functions that give the same bits on every platform. `f32::sin` and the like
//! call the C library of the system the program runs on (glibc, Bionic, musl), and
//! those differ in the last bits between versions: glibc 2.43 rounds `atan2f`, `asinf`
//! and `acosf` correctly, 2.39 does not. One rounding of a number at a near tie goes
//! another way, and the random desks of the tests, or the layout the PC and the
//! headset must agree on, go another way from there. These call the pure Rust `libm`
//! instead, the same code on every system, and `glam` is built with its `libm`
//! feature for the same reason (`Quat::from_axis_angle`, `Mat4::perspective_rh`).
//!
//! The functions are free functions, not methods: a method of a trait would lose to
//! `f32::sin`, which a type always has, and clippy's `disallowed_methods` (the
//! `clippy.toml` of the crates that take the layout's numbers) refuses those, so a
//! call to the system's cannot come back by mistake. Each takes an `f32` or an `f64`.
//!
//! What stays as it is is exact in IEEE 754 on every platform: `+ - * /`, `sqrt`,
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

    /// The same either way a function is called, on both widths: through the module
    /// and through `libm`'s own, the one `glam` calls.
    #[test]
    fn the_functions_are_libms() {
        for x in arguments() {
            let f = x as f32;
            assert_eq!(sin(f).to_bits(), libm::sinf(f).to_bits());
            assert_eq!(cos(f).to_bits(), libm::cosf(f).to_bits());
            assert_eq!(tan(f).to_bits(), libm::tanf(f).to_bits());
            assert_eq!(atan(f).to_bits(), libm::atanf(f).to_bits());
            assert_eq!(atan2(f, 0.3).to_bits(), libm::atan2f(f, 0.3).to_bits());
            assert_eq!(
                exp(f.min(80.0)).to_bits(),
                libm::expf(f.min(80.0)).to_bits()
            );
            assert_eq!(hypot(f, 1.5).to_bits(), libm::hypotf(f, 1.5).to_bits());
            assert_eq!(sin(x).to_bits(), libm::sin(x).to_bits());
            assert_eq!(cos(x).to_bits(), libm::cos(x).to_bits());
            assert_eq!(atan2(x, -0.3).to_bits(), libm::atan2(x, -0.3).to_bits());
            assert_eq!(
                powf(x.abs(), 0.37).to_bits(),
                libm::pow(x.abs(), 0.37).to_bits()
            );
            let unit = sin(x).clamp(-1.0, 1.0);
            assert_eq!(asin(unit).to_bits(), libm::asin(unit).to_bits());
            assert_eq!(acos(unit).to_bits(), libm::acos(unit).to_bits());
            assert_eq!(
                ln(x.abs() + 1e-3).to_bits(),
                libm::log(x.abs() + 1e-3).to_bits()
            );
        }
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
