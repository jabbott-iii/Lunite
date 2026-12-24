//! Tests of the methods that take a value apart: each gives what it holds, and nothing for a value
//! of another kind.

use lunite_json::Json;

/// One value of each kind.
fn kinds() -> [Json; 6] {
    [
        Json::Null,
        Json::Bool(true),
        Json::Number(1.0),
        Json::String("text".to_owned()),
        Json::Array(vec![Json::Null]),
        Json::Object(vec![("key".to_owned(), Json::Number(2.0))]),
    ]
}

#[test]
fn get_finds_a_key_of_an_object_only() {
    let found = kinds().map(|value| value.get("key").cloned());
    let expected = [None, None, None, None, None, Some(Json::Number(2.0))];
    assert_eq!(found, expected);
}

#[test]
fn get_gives_none_for_a_key_the_object_lacks() {
    let object = Json::Object(vec![
        ("a".to_owned(), Json::Null),
        ("b".to_owned(), Json::Bool(false)),
    ]);
    assert_eq!(object.get("a"), Some(&Json::Null));
    assert_eq!(object.get("b"), Some(&Json::Bool(false)));
    assert_eq!(object.get("A"), None);
    assert_eq!(object.get(""), None);
    assert_eq!(Json::Object(Vec::new()).get("a"), None);
}

#[test]
fn get_gives_the_first_of_two_values_in_an_object_made_with_one_key_twice() {
    let object = Json::Object(vec![
        ("a".to_owned(), Json::Number(1.0)),
        ("a".to_owned(), Json::Number(2.0)),
    ]);
    assert_eq!(object.get("a"), Some(&Json::Number(1.0)));
}

#[test]
fn as_str_gives_the_text_of_a_string_only() {
    let found = kinds().map(|value| value.as_str().map(str::to_owned));
    let expected = [None, None, None, Some("text".to_owned()), None, None];
    assert_eq!(found, expected);
}

#[test]
fn as_array_gives_the_values_of_an_array_only() {
    let found = kinds().map(|value| value.as_array().map(<[Json]>::to_vec));
    let expected = [None, None, None, None, Some(vec![Json::Null]), None];
    assert_eq!(found, expected);
}
