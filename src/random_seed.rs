use num_bigint::{BigInt, BigUint};
use num_integer::Integer as _;
use num_traits::{One, ToPrimitive};
use sha3::{
    Shake256,
    digest::{ExtendableOutput, Update, XofReader},
};
use std::{convert::Infallible, sync::LazyLock};

pub(crate) const BBS_STATE_BYTES: usize = 256;

const BBS_MODULUS_HEX: &str = concat!(
    "b8971a31578bee3f9cb6aca560a5e396cc8000f0af8e44941deed0df6fdcf5c8",
    "a8e59b9c836f8574d65b4ebaed6c196e4bec1cf0b652219dc7c596f3636ca3b1",
    "6599ea1a460dbc405db5e7d2e31772b6b65944d594c37b73aed45b2878066d5a",
    "27eedae093319b4dd837ca432f15b086419da752584965f4dab1ebcc43ebc05e",
    "5d7994d06eebaabd2b3c6aaa5b870b278bb794a84fee55cdb27876f48def8b6a",
    "1a80cd6135703cef3c8af4186d20fc403e88fce4d156dd85cead41152a6727b1",
    "a08f57d68155446529dca53e65464aa7470e16e0adaceb51c4f0576879ee6fed",
    "48b2b2c698acbd9eb177ae3ba1ca6b8fa4e18792df6274fe2f5b802c91895c1d",
);
const BBS_MODULUS_BYTES: [u8; BBS_STATE_BYTES] = decode_hex(BBS_MODULUS_HEX);
static BBS_MODULUS: LazyLock<BigUint> =
    LazyLock::new(|| BigUint::from_bytes_be(&BBS_MODULUS_BYTES));

pub(crate) fn bbs_modulus() -> &'static BigUint {
    &BBS_MODULUS
}

pub(crate) fn plausible_bbs_modulus(modulus: &BigUint) -> bool {
    modulus.bit(0) && !modulus.bit(1) && modulus.to_u64().is_none_or(|value| value >= 21)
}

pub(crate) fn bbs_initial_state<E>(
    modulus: &BigUint,
    mut fill: impl FnMut(&mut [u8]) -> Result<(), E>,
) -> Result<BigUint, E> {
    let bits = modulus.bits();
    let size = bits.div_ceil(8) as usize;
    let mask = u8::MAX >> ((8 - bits % 8) % 8);
    let mut bytes = vec![0; size];
    loop {
        fill(&mut bytes)?;
        bytes[size - 1] &= mask;
        let seed = BigUint::from_bytes_le(&bytes);
        if seed <= BigUint::one() || &seed >= modulus || !seed.gcd(modulus).is_one() {
            continue;
        }
        let state = (&seed * &seed) % modulus;
        if !state.is_one() {
            return Ok(state);
        }
    }
}

#[cfg(test)]
#[test]
fn custom_bbs_masks_unused_seed_bits() {
    let modulus = BigUint::from(77_u8);
    let mut requested = 0;
    let state = bbs_initial_state(&modulus, |out| {
        requested += 1;
        assert_eq!(requested, 1);
        assert_eq!(out.len(), 1);
        out[0] = 0x84;
        Ok::<_, Infallible>(())
    })
    .unwrap();
    assert_eq!(state, BigUint::from(16_u8));
}

pub(crate) fn bbs_from_seed(seed: &BigInt, modulus: &BigUint) -> BigUint {
    let mut reader = seed_reader(b"Axtra BBS seed v1", &seed.to_signed_bytes_le());
    let result = bbs_initial_state(modulus, |bytes| {
        reader.read(bytes);
        Ok::<_, Infallible>(())
    });
    match result {
        Ok(state) => state,
        Err(never) => match never {},
    }
}

fn seed_reader(domain: &[u8], seed: &[u8]) -> impl XofReader + use<> {
    let mut xof = Shake256::default();
    xof.update(domain);
    xof.update(&[0]);
    xof.update(seed);
    xof.finalize_xof()
}

pub(crate) fn chacha_key(seed: u64) -> [u8; 32] {
    let mut key = [0; 32];
    seed_reader(b"Axtra ChaCha20 seed v1", &seed.to_le_bytes()).read(&mut key);
    key
}

// Both IR arguments and the fixed modulus use canonical lowercase hex.
pub(crate) const fn decode_hex<const N: usize>(text: &str) -> [u8; N] {
    let mut out = [0; N];
    decode_hex_into(text, &mut out);
    out
}

pub(crate) const fn decode_hex_into(text: &str, out: &mut [u8]) {
    const fn nibble(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("invalid hex nibble"),
        }
    }
    let hex = text.as_bytes();
    assert!(
        hex.len() == 2 * out.len(),
        "wrong length for encoded random state"
    );
    let mut i = 0;
    while i < out.len() {
        out[i] = nibble(hex[2 * i]) << 4 | nibble(hex[2 * i + 1]);
        i += 1;
    }
}
