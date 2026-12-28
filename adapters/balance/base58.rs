//! Base58 display for public account addresses.
pub(super) const ALPHABET: &[u8; 58] =
    b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

pub fn encode(input: &[u8]) -> String {
    let leading = input.iter().take_while(|b| **b == 0).count();
    let mut digits: Vec<u8> = Vec::new();
    for &byte in &input[leading..] {
        let mut carry = u16::from(byte);
        for digit in &mut digits {
            carry += u16::from(*digit) * 256;
            *digit = (carry % 58) as u8;
            carry /= 58;
        }
        while carry != 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let mut result = "1".repeat(leading);
    for digit in digits.into_iter().rev() {
        result.push(ALPHABET[digit as usize] as char);
    }
    result
}
