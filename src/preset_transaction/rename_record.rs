//! Test-only bound journal envelope. It is not an approval or a writer.
//! CRC32 detects accidental damage; the caller must separately supply the
//! approved slot, exact file identities, bytes and observed security metadata.
use super::{journal, rename_plan::{self,Name,Snapshot,Step}, target::{Identity,Slot}, Phase,MAX_BYTES};

const MAGIC:&[u8;4]=b"FPJ2";
const SEC_MAX:usize=64*1024;
const ID:usize=24;
const PREFIX:usize=8+32+ID*2;
const SNAP:usize=ID+16;
pub(super) const LIMIT:usize=PREFIX+2*(SNAP+MAX_BYTES+SEC_MAX)+4;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) struct Bound<'a>{
    pub binding:[u8;32],
    pub slot:Slot,
    pub phase:Phase,
    pub before:Snapshot<'a>,
    pub proposed:Snapshot<'a>,
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(super) enum Error{Invalid,Damaged,WrongApproval}
fn valid(r:Bound<'_>)->bool{
    if r.binding==[0;32]{return false;}
    let (a,b)=match r.phase{Phase::PendingApply|Phase::Applied=>(r.before,r.proposed),Phase::PendingRestore|Phase::Restored=>(r.proposed,r.before)};
    let (leaf,escrow,stage,step)=match r.phase{
        Phase::PendingApply|Phase::PendingRestore=>(Name::Present(a),Name::Absent,Name::Present(b),Step::MoveSourceToEscrow),
        Phase::Applied|Phase::Restored=>(Name::Present(b),Name::Present(a),Name::Absent,Step::Stable),
    };
    rename_plan::next(r.slot,r.slot,r.phase,r.before,r.proposed,leaf,escrow,stage)==step
}
fn put_id(out:&mut Vec<u8>,id:Identity){
    out.extend_from_slice(&id.volume.to_le_bytes());out.extend_from_slice(&id.file);
}
fn put_snapshot(out:&mut Vec<u8>,s:Snapshot<'_>){
    put_id(out,s.id);
    out.extend_from_slice(&s.attrs.to_le_bytes());
    out.extend_from_slice(&s.links.to_le_bytes());
    out.extend_from_slice(&(s.bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&(s.security.len() as u32).to_le_bytes());
    out.extend_from_slice(s.bytes);out.extend_from_slice(s.security);
}
pub(super) fn encode(r:Bound<'_>)->Result<Vec<u8>,Error>{
    if !valid(r){return Err(Error::Invalid);}
    let mut out=Vec::with_capacity(PREFIX+2*SNAP+r.before.bytes.len()+r.proposed.bytes.len()+r.before.security.len()+r.proposed.security.len()+4);
    out.extend_from_slice(MAGIC);
    let p=match r.phase{Phase::PendingApply=>1,Phase::Applied=>2,Phase::PendingRestore=>3,Phase::Restored=>4};
    out.extend_from_slice(&[p,0,0,0]);
    out.extend_from_slice(&r.binding);
    put_id(&mut out,r.slot.profile);put_id(&mut out,r.slot.parent);
    put_snapshot(&mut out,r.before);put_snapshot(&mut out,r.proposed);
    let crc=journal::checksum(&out);out.extend_from_slice(&crc.to_le_bytes());
    Ok(out)
}
fn take<'a>(input:&mut &'a [u8],n:usize)->Result<&'a [u8],Error>{
    if n>input.len(){return Err(Error::Invalid);}
    let (head,tail)=input.split_at(n);*input=tail;Ok(head)
}
fn u32_from(input:&mut &[u8])->Result<u32,Error>{Ok(u32::from_le_bytes(take(input,4)?.try_into().unwrap()))}
fn get_id(input:&mut &[u8])->Result<Identity,Error>{
    let volume=u64::from_le_bytes(take(input,8)?.try_into().unwrap());
    let file=take(input,16)?.try_into().unwrap();
    Ok(Identity{volume,file})
}
fn get_snapshot<'a>(input:&mut &'a [u8])->Result<Snapshot<'a>,Error>{
    let id=get_id(input)?;let attrs=u32_from(input)?;let links=u32_from(input)?;
    let len=u32_from(input)? as usize;let sec=u32_from(input)? as usize;
    if !(1..=MAX_BYTES).contains(&len)||!(1..=SEC_MAX).contains(&sec){return Err(Error::Invalid);}
    let bytes=take(input,len)?;let security=take(input,sec)?;
    Ok(Snapshot{id,attrs,links,bytes,security})
}
// Decode only. A decoded record must never itself be used as approval.
pub(super) fn parse(bytes:&[u8])->Result<Bound<'_>,Error>{
    if !(PREFIX+2*SNAP+8..=LIMIT).contains(&bytes.len())||&bytes[..4]!=MAGIC||bytes[5..8]!=[0;3]{
        return Err(Error::Invalid);
    }
    let end=bytes.len()-4;
    let stored=u32::from_le_bytes(bytes[end..].try_into().unwrap());
    if journal::checksum(&bytes[..end])!=stored{return Err(Error::Damaged);}
    let phase=match bytes[4]{1=>Phase::PendingApply,2=>Phase::Applied,3=>Phase::PendingRestore,4=>Phase::Restored,_=>return Err(Error::Invalid)};
    let binding=bytes[8..40].try_into().unwrap();
    let mut rest=&bytes[40..end];
    let slot=Slot{profile:get_id(&mut rest)?,parent:get_id(&mut rest)?};
    let before=get_snapshot(&mut rest)?;let proposed=get_snapshot(&mut rest)?;
    let r=Bound{binding,slot,phase,before,proposed};
    if !rest.is_empty()||!valid(r){return Err(Error::Invalid);}
    Ok(r)
}
pub(super) fn admit<'a>(bytes:&'a [u8],expected:Bound<'_>)->Result<Bound<'a>,Error>{
    let actual=parse(bytes)?;
    if actual!=expected||!valid(expected){return Err(Error::WrongApproval);}
    Ok(actual)
}

#[cfg(test)]
mod tests{
    use super::*;
    fn id(n:u8)->Identity{Identity{volume:3,file:[n;16]}}
    fn snap(n:u8,bytes:&[u8])->Snapshot<'_>{Snapshot{id:id(n),bytes,attrs:0x20,security:b"descriptor",links:1}}
    fn example(phase:Phase)->Bound<'static>{Bound{binding:[7;32],slot:Slot{profile:id(1),parent:id(2)},phase,
        before:snap(3,b"quality=3"),proposed:snap(4,b"quality=1")}}
    #[test]
    fn exact_slot_ids_security_and_phase_roundtrip(){
        for phase in [Phase::PendingApply,Phase::Applied,Phase::PendingRestore,Phase::Restored]{
            let r=example(phase);let bytes=encode(r).unwrap();
            assert_eq!(parse(&bytes),Ok(r));assert_eq!(admit(&bytes,r),Ok(r));
            assert_eq!(encode(parse(&bytes).unwrap()).unwrap(),bytes);
        }
    }
    #[test]
    fn valid_reencoded_foreign_journal_cannot_authorize_itself(){
        let r=example(Phase::PendingApply);
        for changed in [
            Bound{binding:[8;32],..r},Bound{phase:Phase::PendingRestore,..r},
            Bound{slot:Slot{profile:id(8),..r.slot},..r},
            Bound{before:Snapshot{id:id(7),..r.before},..r},
            Bound{proposed:Snapshot{id:id(9),..r.proposed},..r},
            Bound{before:Snapshot{bytes:b"quality=4",..r.before},..r},
            Bound{before:Snapshot{security:b"other",..r.before},proposed:Snapshot{security:b"other",..r.proposed},..r},
        ]{
            let bytes=encode(changed).unwrap();assert_eq!(parse(&bytes),Ok(changed));
            assert_eq!(admit(&bytes,r),Err(Error::WrongApproval));
        }
    }
    #[test]
    fn damaged_truncated_and_oversized_records_refuse(){
        let r=example(Phase::PendingApply);let bytes=encode(r).unwrap();
        for n in 0..bytes.len(){assert!(parse(&bytes[..n]).is_err());}
        let mut damaged=bytes.clone();
        for i in 0..bytes.len(){
            damaged[i]^=1;assert!(parse(&damaged).is_err());damaged[i]^=1;
        }
        let mut extended=bytes.clone();extended.push(0);assert!(parse(&extended).is_err());
        let mut length=bytes.clone();
        let n=PREFIX+ID+8;length[n..n+4].copy_from_slice(&u32::MAX.to_le_bytes());
        let end=length.len()-4;let c=journal::checksum(&length[..end]);length[end..].copy_from_slice(&c.to_le_bytes());
        assert_eq!(parse(&length),Err(Error::Invalid));
        assert_eq!(parse(&vec![0;LIMIT+1]),Err(Error::Invalid));
        assert_eq!(encode(Bound{proposed:Snapshot{links:2,..r.proposed},..r}),Err(Error::Invalid));
        assert_eq!(encode(Bound{proposed:Snapshot{id:r.before.id,..r.proposed},..r}),Err(Error::Invalid));
    }
}
