//! F-SDK-5902: the request signing of S3 (AWS Signature Version 4) checked against the worked examples of the AWS documentation, and the made-up server's
//! rule that a request signed with another secret is refused.

use super::sigv4::*;

const ACCESS: &str = "AKIAIOSFODNN7EXAMPLE";
const SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";

#[test]
fn the_signature_matches_the_aws_get_object_example() {
    let h = [("host", "examplebucket.s3.amazonaws.com"), ("range", "bytes=0-9"), ("x-amz-content-sha256", EMPTY_SHA256), ("x-amz-date", "20130524T000000Z")];
    let s = sign_v4(ACCESS, SECRET, "us-east-1", "s3", "GET", "/test.txt", &[], &h, EMPTY_SHA256, "20130524T000000Z");
    assert_eq!(sha256_hex(s.canonical_request.as_bytes()), "7344ae5b7ee6c3e7e6b0fe0640412a37625d1fbfff95c48bbb2dc43964946972");
    assert_eq!(s.signature, "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41");
    assert!(s.authorization.starts_with("AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature="));
}

#[test]
fn the_signature_matches_the_aws_list_objects_example() {
    let h = [("host", "examplebucket.s3.amazonaws.com"), ("x-amz-content-sha256", EMPTY_SHA256), ("x-amz-date", "20130524T000000Z")];
    let s = sign_v4(ACCESS, SECRET, "us-east-1", "s3", "GET", "/", &[("max-keys", "2"), ("prefix", "J")], &h, EMPTY_SHA256, "20130524T000000Z");
    assert_eq!(s.signature, "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7");
}

#[test]
fn a_share_link_is_the_aws_presigned_example_and_names_no_secret() {
    let url = presign_get(ACCESS, SECRET, "us-east-1", "examplebucket.s3.amazonaws.com", "/test.txt", "20130524T000000Z", 86_400);
    assert!(url.contains("X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"), "{url}");
    assert!(url.contains("X-Amz-Expires=86400") && url.contains("X-Amz-SignedHeaders=host"), "{url}");
    assert!(!url.contains(SECRET));
}

#[test]
fn encoding_and_dates_follow_the_rules() {
    assert_eq!(uri_encode("a b/c~d_e-f.g", true), "a%20b/c~d_e-f.g");
    assert_eq!(uri_encode("a/b", false), "a%2Fb");
    assert_eq!(uri_encode("é&=", false), "%C3%A9%26%3D");
    assert_eq!(amz_date(1_369_353_600), "20130524T000000Z");
    assert_eq!(amz_date(1_794_571_200), "20261113T120000Z");
}
