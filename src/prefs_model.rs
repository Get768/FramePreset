//! Small versioned preference codec. No unknown fields are applied.

use crate::i18n::{LOCALES,SHIPPED};

pub const MAX_BYTES:usize=128;
const MAGIC:&str="FRAMEPRESET-RUST-PREFS ";
const VERSION:&str="FRAMEPRESET-RUST-PREFS 1";

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum DecodeError{Invalid,UnknownVersion}

pub fn decode(bytes:&[u8])->Result<usize,DecodeError>{
    if bytes.len()>MAX_BYTES || !bytes.is_ascii(){return Err(DecodeError::Invalid);}
    let s=std::str::from_utf8(bytes).map_err(|_|DecodeError::Invalid)?;
    let Some((head,body))=s.split_once('\n') else{return Err(DecodeError::Invalid);};
    if head!=VERSION {
        return Err(if head.strip_prefix(MAGIC).is_some_and(|v|!v.is_empty()&&v.bytes().all(|b|b.is_ascii_digit())){DecodeError::UnknownVersion}else{DecodeError::Invalid});
    }
    let raw=body.strip_prefix("language=").and_then(|v|v.strip_suffix('\n')).ok_or(DecodeError::Invalid)?;
    LOCALES[..SHIPPED].iter().position(|(tag,_)|*tag==raw).ok_or(DecodeError::Invalid)
}

pub fn encode(language:usize)->Option<Vec<u8>> {
    LOCALES.get(language).filter(|_|language<SHIPPED)
        .map(|(tag,_)|format!("{VERSION}\nlanguage={tag}\n").into_bytes())
}

pub fn choose(explicit:Option<usize>,saved:Option<usize>,system:usize)->usize{
    explicit.or(saved).filter(|v|*v<SHIPPED).unwrap_or(system.min(SHIPPED-1))
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn exact_known_tags_roundtrip(){
        for n in 0..SHIPPED {let b=encode(n).unwrap();assert_eq!(decode(&b),Ok(n));assert!(b.len()<=MAX_BYTES);}
        assert!(encode(SHIPPED).is_none());
    }
    #[test] fn corrupt_or_conflicting_input_is_ignored(){
        for bad in [b"".as_slice(),b"FRAMEPRESET-RUST-PREFS 1\nlanguage=ru\nlanguage=ja\n",
            b"FRAMEPRESET-RUST-PREFS 1\nlanguage=../../ru\n",b"FRAMEPRESET-RUST-PREFS 1\nlanguage=ru\nhud=unapproved\n",
            b"FRAMEPRESET-RUST-PREFS 1\nlanguage=ru\0\n",b"FRAMEPRESET-RUST-PREFS 1\nlanguage=RU\n",
            b"FRAMEPRESET-RUST-PREFS 1\r\nlanguage=ru\r\n"] {
            assert_eq!(decode(bad),Err(DecodeError::Invalid));
        }
        assert_eq!(decode(&vec![b'a';MAX_BYTES+1]),Err(DecodeError::Invalid));
        assert_eq!(decode(b"FRAMEPRESET-RUST-PREFS 2\nlocale=ru\n"),Err(DecodeError::UnknownVersion));
    }
    #[test] fn language_precedence_does_not_require_a_write(){
        assert_eq!(choose(Some(7),Some(1),0),7);
        assert_eq!(choose(None,Some(1),0),1);
        assert_eq!(choose(None,None,0),0);
    }
}
