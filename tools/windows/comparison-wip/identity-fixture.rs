// Hosted test overlay only. This file is appended to the reviewed csv_file.rs
// only after building the unmodified WIP GUI executable.
#[cfg(test)]
mod hosted_compare_identity {
    use super::*;
    use std::path::Path;

    #[test]
    #[ignore="requires fixed local Windows NTFS and the isolated hosted runner"]
    fn same_identity_refused_equal_bytes_on_distinct_files_compare() {
        let cwd=std::env::current_dir().unwrap();
        let temp=std::env::temp_dir();
        assert_eq!(temp,cwd.join("Temp"));
        let root=temp.join("Synthetic compare identity");
        fs::create_dir(&root).expect("create fresh synthetic folder");
        let before=root.join("До записи.csv");
        let equal=root.join("Copied bytes.csv");
        let alias=root.join("Hard-linked alias.csv");
        let bytes=include_bytes!("../../examples/synthetic-compare-before.csv");
        for name in [&before,&equal] {
            let mut file=fs::OpenOptions::new().create_new(true).write(true).open(name).unwrap();
            file.write_all(bytes).unwrap();
        }
        fs::hard_link(&before,&alias).expect("link within the same owned fixture only");
        fn path(p:&Path)->&str{p.to_str().expect("Unicode synthetic local path")}
        assert!(matches!(compare_recordings(path(&before),path(&before)),Err(Compared::SameFile)));
        assert!(matches!(compare_recordings(path(&before),path(&alias)),Err(Compared::SameFile)));
        let distinct=compare_recordings(path(&before),path(&equal)).unwrap_or_else(|_|panic!("distinct equal-byte recordings must compare"));
        assert!(distinct.metadata_complete);
        assert_eq!((distinct.before.samples,distinct.after.samples),(50,50));
        assert_eq!((distinct.before.present_rate,distinct.after.present_rate),(10.0,10.0));
        for name in [&alias,&equal,&before] {
            assert_eq!(fs::read(name).unwrap(),bytes.as_slice());
            fs::remove_file(name).expect("remove checked synthetic file");
        }
        fs::remove_dir(&root).expect("remove empty owned folder");
    }
}
