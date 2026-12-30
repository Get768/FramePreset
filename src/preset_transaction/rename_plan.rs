//! Test-only three-name, no-replace transaction contract. No paths or I/O.
//! An independently approved slot and two held file identities/contents are
//! prerequisites; journal phase alone never authorizes a rename.
use super::{target::{Identity, Slot}, Phase, MAX_BYTES};

const MAX_SECURITY_BYTES:usize=64*1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Snapshot<'a> {
    pub id:Identity,
    pub bytes:&'a [u8],
    pub attrs:u32,
    pub security:&'a [u8],
    pub links:u32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Name<'a>{Absent, Present(Snapshot<'a>), Unverified}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Step{Refuse, MoveSourceToEscrow, PublishCandidate, Complete, Stable}

fn present(id:Identity)->bool{id.volume!=0&&id.file!=[0;16]}
fn valid(slot:Slot,s:Snapshot<'_>)->bool {
    present(s.id)&&s.id.volume==slot.parent.volume&&s.id!=slot.parent&&s.id!=slot.profile&&
    s.links==1&&(1..=MAX_BYTES).contains(&s.bytes.len())&&
    (1..=MAX_SECURITY_BYTES).contains(&s.security.len())&&
    // Do not admit directories, reparse points, devices, readonly,
    // compressed/encrypted/sparse/offline or other special attributes.
    // These are normal/archive files in the disposable fixture.
    s.attrs!=0&&s.attrs&!(0x20|0x80)==0
}
pub(super) fn next(approved:Slot,observed:Slot,phase:Phase,before:Snapshot<'_>,proposed:Snapshot<'_>,
                   leaf:Name<'_>,escrow:Name<'_>,stage:Name<'_>)->Step {
    use Name::*;use Step::*;
    let (source,candidate)=match phase{
        Phase::PendingApply|Phase::Applied=>(before,proposed),
        Phase::PendingRestore|Phase::Restored=>(proposed,before),
    };
    if approved!=observed||!present(approved.profile)||!present(approved.parent)||
       approved.profile==approved.parent||approved.profile.volume!=approved.parent.volume||
       !valid(approved,source)||!valid(approved,candidate)||source.id==candidate.id||
       source.bytes==candidate.bytes||source.attrs!=candidate.attrs||source.security!=candidate.security {
        return Refuse;
    }
    let pending=matches!(phase,Phase::PendingApply|Phase::PendingRestore);
    // Name::Absent must be a positively observed absent literal child,
    // never a sharing error, unreadable file or path fallback.
    match (leaf,escrow,stage) {
        (Present(a),Absent,Present(b)) if pending&&a==source&&b==candidate=>MoveSourceToEscrow,
        (Absent,Present(a),Present(b)) if pending&&a==source&&b==candidate=>PublishCandidate,
        (Present(b),Present(a),Absent) if a==source&&b==candidate=>if pending{Complete}else{Stable},
        _=>Refuse,
    }
}

#[cfg(test)]
mod tests {
    use super::{Name::*,Step::*,*};
    use super::super::Phase::*;
    fn id(n:u8)->Identity{Identity{volume:3,file:[n;16]}}
    const OLD:&[u8]=b"<config quality='3'/>";
    const NEW:&[u8]=b"<config quality='1'/>";
    fn s(n:u8,bytes:&[u8])->Snapshot<'_>{Snapshot{id:id(n),bytes,attrs:0x20,security:b"fixture descriptor",links:1}}
    fn slot()->Slot{Slot{profile:id(1),parent:id(2)}}
    #[test]
    fn exact_three_names_cover_apply_gap_and_explicit_restore() {
        let p=slot();let a=s(3,OLD);let b=s(4,NEW);
        for (phase,source,candidate) in [(PendingApply,a,b),(PendingRestore,b,a)]{
            assert_eq!(next(p,p,phase,a,b,Present(source),Absent,Present(candidate)),MoveSourceToEscrow);
            assert_eq!(next(p,p,phase,a,b,Absent,Present(source),Present(candidate)),PublishCandidate);
            assert_eq!(next(p,p,phase,a,b,Present(candidate),Present(source),Absent),Complete);
        }
        assert_eq!(next(p,p,Applied,a,b,Present(b),Present(a),Absent),Stable);
        assert_eq!(next(p,p,PendingRestore,a,b,Present(a),Absent,Present(b)),Refuse);
        assert_eq!(next(p,p,PendingApply,a,b,Present(b),Absent,Present(a)),Refuse);
        assert_eq!(next(p,p,Restored,a,b,Present(a),Present(b),Absent),Stable);
        for phase in [Applied,Restored]{
            assert_eq!(next(p,p,phase,a,b,Present(a),Absent,Present(b)),Refuse);
            assert_eq!(next(p,p,phase,a,b,Absent,Present(a),Present(b)),Refuse);
        }
    }
    #[test]
    fn foreign_and_unverified_occupants_are_never_replaced_or_treated_as_absent() {
        let p=slot();let a=s(3,OLD);let b=s(4,NEW);
        for foreign in [Present(s(5,OLD)),Present(s(5,NEW)),Present(s(3,b"changed")),Unverified]{
            assert_eq!(next(p,p,PendingApply,a,b,Present(a),foreign,Present(b)),Refuse);
            assert_eq!(next(p,p,PendingApply,a,b,foreign,Present(a),Present(b)),Refuse);
            assert_eq!(next(p,p,PendingApply,a,b,Absent,Present(a),foreign),Refuse);
        }
        assert_eq!(next(p,p,PendingApply,a,b,Absent,Absent,Present(b)),Refuse);
        assert_eq!(next(p,p,PendingApply,a,b,Present(b),Absent,Absent),Refuse);
        assert_eq!(next(p,p,PendingApply,a,b,Present(b),Present(a),Present(b)),Refuse);
    }
    #[test]
    fn approval_metadata_and_candidate_must_match_before_any_step() {
        let p=slot();let a=s(3,OLD);let b=s(4,NEW);
        let wrong=Slot{parent:id(9),..p};
        assert_eq!(next(p,wrong,PendingApply,a,b,Present(a),Absent,Present(b)),Refuse);
        for bad in [
            Snapshot{id:a.id,..b},Snapshot{id:p.parent,..b},Snapshot{id:Identity{volume:4,..b.id},..b},
            Snapshot{links:2,..b},Snapshot{attrs:0x400,..b},Snapshot{attrs:1,..b},
            Snapshot{attrs:0x80,..b},Snapshot{security:b"foreign descriptor",..b},
            Snapshot{security:b"",..b},Snapshot{bytes:OLD,..b},Snapshot{bytes:b"",..b}
        ] {
            assert_eq!(next(p,p,PendingApply,a,bad,Present(a),Absent,Present(bad)),Refuse);
        }
        let oversized=vec![b'x';MAX_SECURITY_BYTES+1];
        let bad=Snapshot{security:&oversized,..b};
        assert_eq!(next(p,p,PendingApply,a,bad,Present(a),Absent,Present(bad)),Refuse);
    }
}
