// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_web::doc::{Control, ControlKind, Doc};
    pub use serde::{Deserialize, Serialize};
}
use moved_names::*;
use iyakki_chatrun::apps::browser_forms::*;

    use iyakki_web::doc::from_html;

    fn p() -> Profile {
        Profile { name: "Ada Lovelace".into(), email: "ada@example.org".into(), phone: "+44 20 7946 0000".into(), street: "12 Analytical Way".into(), city: "London".into(), postcode: "N1 9GU".into(), country: "United Kingdom".into(), ..Profile::default() }
    }

    fn kinds(html: &str) -> Vec<Option<Field>> {
        from_html(html).controls.iter().filter(|c| c.kind == ControlKind::Text).map(classify).collect()
    }

    #[test]
    fn fields_are_recognised_from_their_names_and_placeholders_and_secrets_never_are() {
        let k = kinds("<form><input name=email><input name=user_email><input name=phoneNumber><input name=postCode><input name=zip><input name=first_name><input name=lname><input name=fullName><input name=city><input name=addr1><input name=company><input placeholder='Your name'></form>");
        use Field::*;
        assert_eq!(k, vec![Some(Email), Some(Email), Some(Phone), Some(Postcode), Some(Postcode), Some(First), Some(Last), Some(Name), Some(City), Some(Street), Some(Org), Some(Name)]);
        let never = kinds("<form><input name=cc_number><input name=card_name><input name=cvv><input name=ssn><input name=username><input name=search_q><input name=account_name><input name=address2><input name=apartment><input name=hotel><input name=file_name><input name=company_tax_id><input name=q></form>");
        assert!(never.iter().all(Option::is_none), "{never:?}");
        // a user name or a product name is not a person's name
        assert_eq!(kinds("<form><input name=name_of_product><input name=display_name><input name=name></form>"), vec![None, None, Some(Name)]);
    }

    #[test]
    fn the_form_with_the_most_matching_fields_is_filled_and_filled_fields_are_left_alone() {
        let doc = from_html("<form action=/news><input name=email></form><form action=/order><input name=fullname><input name=email><input name=phone><input name=street><input name=city><input name=zip><select name=country><option value=''>Choose<option value=DE>Germany<option value=GB>United Kingdom</select><input type=password name=pw><input name=coupon></form>");
        let plan1 = plan(&doc, &p(), None, &|_| String::new());
        let names: Vec<Field> = plan1.iter().map(|f| f.field).collect();
        assert_eq!(names, vec![Field::Name, Field::Email, Field::Phone, Field::Street, Field::City, Field::Postcode, Field::Country]);
        let country = plan1.last().unwrap();
        assert_eq!((doc.controls[country.control].options[country.option.unwrap()].value.as_str(), country.value.as_str()), ("GB", "United Kingdom"));
        assert!(plan1.iter().all(|f| doc.controls[f.control].form == Some(1)), "the order form, not the newsletter box");
        // something already typed in the e-mail field is not overwritten
        let email_ctl = doc.controls.iter().position(|c| c.name == "email" && c.form == Some(1)).unwrap();
        let plan2 = plan(&doc, &p(), None, &|i| if i == email_ctl { "me@else.org".into() } else { String::new() });
        assert!(!plan2.iter().any(|f| f.field == Field::Email));
        // a named form is the only one looked at
        let only0 = plan(&doc, &p(), Some(Some(0)), &|_| String::new());
        assert_eq!(only0.len(), 1);
        // nothing known, nothing filled
        assert!(plan(&doc, &Profile::default(), None, &|_| String::new()).is_empty());
    }

    #[test]
    fn first_and_last_names_come_from_the_full_name_and_back() {
        let q = p();
        assert_eq!((q.get(Field::First).as_str(), q.get(Field::Last).as_str()), ("Ada", "Lovelace"));
        let r = Profile { first: "Grace".into(), last: "Brewster Murray Hopper".into(), ..Profile::default() };
        assert_eq!(r.get(Field::Name), "Grace Brewster Murray Hopper");
        let mut s = Profile::default();
        assert!(s.is_empty());
        s.set(Field::Email, "  a@b.org\n").unwrap();
        assert_eq!(s.lines(), vec!["email: a@b.org"]);
        assert!(s.set(Field::Street, &"x".repeat(MAX_VALUE + 1)).is_err());
        assert_eq!(Field::from_key("Company"), Some(Field::Org));
        assert_eq!(Field::from_key("ssn"), None, "there is no field for what must not be kept");
    }

    #[test]
    fn the_details_live_in_the_vault_and_in_no_plain_file() {
        use crate::apps::tests::cx_with_admin_store;
        let cx = cx_with_admin_store("forms-profile");
        assert!(load(&cx).unwrap_err().contains("locked"));
        cx.services.on_login("root", "rootpass12", true);
        assert_eq!(load(&cx).unwrap(), Profile::default());
        save(&cx, &p()).unwrap();
        assert_eq!(load(&cx).unwrap(), p());
        assert!(!std::fs::read_dir(cx.data_dir()).unwrap().flatten().any(|e| std::fs::read_to_string(e.path()).is_ok_and(|t| t.contains("ada@example.org"))), "in no readable file");
        save(&cx, &Profile::default()).unwrap();
        assert_eq!(load(&cx).unwrap(), Profile::default(), "an empty profile removes it");
    }
