use serde_json::{json, Value};

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

pub fn request(action: &str, input: &Value) -> Result<Value, String> {
    let account = field(input, "account").trim();
    let password = field(input, "password");
    let post = |path: &str, body: Value| Ok(json!({"path":path,"body":body}));
    let get = |path: &str, query: Value| Ok(json!({"path":path,"query":query}));
    let invalid = |message: &str| Err(message.to_owned());

    match action {
        "login" => {
            if account.is_empty() || password.is_empty() {
                return invalid("Заполните Логин/Email и Пароль");
            }
            post("/api/auth/login", json!({
                "email":account,"login":account,"username":account,"password":password,
            }))
        }
        "register" | "link" => {
            let email = field(input, "email").trim();
            let confirmation = field(input, "confirmation");
            let sub_id = field(input, "subId").trim();
            if action == "register" {
                if account.is_empty() || email.is_empty() || password.is_empty() {
                    return invalid("Заполните все поля регистрации");
                }
                if !confirmation.is_empty() && confirmation != password {
                    return invalid("Пароли не совпадают");
                }
                post("/api/account/register/start", json!({
                    "login":account,"email":email,"password":password,
                    "repeat_password":password,"mode":"register",
                }))
            } else {
                if account.is_empty() || password.is_empty() || sub_id.is_empty() {
                    return invalid("Заполните Логин, Пароль и Ключ подписки");
                }
                post("/api/account/register/start", json!({
                    "login":account,"email":account,"password":password,
                    "repeat_password":password,"mode":"sub","sub_id":sub_id,
                }))
            }
        }
        "reset_start" => {
            let email = field(input, "email").trim();
            if email.is_empty() { return invalid("Введите email"); }
            post("/api/account/password-reset/start", json!({"email":email}))
        }
        "reset_verify" | "reset_finish" => {
            let challenge = field(input, "challenge");
            let code = field(input, "code").trim();
            if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
                return invalid("Введите шестизначный код из письма");
            }
            if action == "reset_verify" {
                return post("/api/account/password-reset/verify", json!({"challenge_id":challenge,"code":code}));
            }
            let confirmation = field(input, "confirmation");
            if password.chars().count() < 8 { return invalid("Пароль должен содержать не менее 8 символов"); }
            if password != confirmation { return invalid("Пароли не совпадают"); }
            post("/api/account/password-reset/finish", json!({
                "challenge_id":challenge,"code":code,"password":password,"repeat_password":confirmation,
            }))
        }
        "confirm" => {
            let challenge = field(input, "challenge");
            let code = field(input, "code").trim();
            if challenge.is_empty() || code.is_empty() {
                return invalid("Введите код подтверждения из письма");
            }
            post("/api/account/register/confirm", json!({"challenge_id":challenge,"code":code}))
        }
        "trial_check" => get("/api/auth/trial_check", json!({"email":account})),
        "trial" => post("/api/auth/trial", json!({"user_id":account,"email":account,"days":7})),
        "payment" => {
            if account.is_empty() {
                return invalid("Укажите логин или email для оплаты");
            }
            let mut query = json!({"email":account,"months":input["months"].as_i64().unwrap_or_default().to_string()});
            let promo = field(input, "promo").trim();
            if !promo.is_empty() {
                query["promo"] = json!(promo);
            }
            get("/api/pay/create", query)
        }
        _ => invalid("Неизвестная операция аккаунта"),
    }
}

pub fn response(action: &str, input: &Value) -> Result<Value, String> {
    let status = input["status"].as_i64().unwrap_or_default();
    let transport_ok = input["transportOk"].as_bool().unwrap_or(false);
    let ok = transport_ok && (200..300).contains(&status);
    let data: Value = serde_json::from_str(field(input, "body")).unwrap_or(Value::Null);
    let fallback = field(input, "fallback").trim();
    let message = |key: &str| field(&data, key);
    let first = |values: &[&str]| {
        values.iter().find(|value| !value.is_empty()).copied().unwrap_or("").to_owned()
    };
    let auth = |account: String| json!({"account":account,"data":data});
    match action {
        "login" if ok => Ok(auth(first(&[&message("username"), &message("email"), &fallback]))),
        "login" => {
            let default = if matches!(status, 400 | 401 | 403) {
                "Неверный логин или пароль".to_owned()
            } else {
                format!("Ошибка сервера авторизации (HTTP {status})")
            };
            Err(first(&[&message("message"), &message("detail"), &default]))
        }
        "register" => {
            let id = message("challenge_id");
            if message("status") == "verification_required" || !id.is_empty() {
                return Ok(json!({"challenge":id}));
            }
            if ok {
                Ok(auth(first(&[&message("username"), &fallback])))
            } else {
                let default = format!("Ошибка регистрации (HTTP {status})");
                Err(first(&[&message("message"), &message("detail"), &default]))
            }
        }
        "link" if ok => Ok(auth(first(&[&message("username"), &fallback]))),
        "link" => Err(first(&[&message("message"), "Неверный ключ подписки или логин/пароль"])),
        "reset_start" if ok && !message("challenge_id").is_empty() =>
            Ok(json!({"challenge":message("challenge_id")})),
        "reset_verify" | "reset_finish" if ok && data["ok"] == true => Ok(data),
        "reset_start" | "reset_verify" | "reset_finish" =>
            Err(first(&[&message("message"), "Не удалось выполнить восстановление пароля"])),
        "confirm" if ok => Ok(auth(first(&[&message("username"), &fallback]))),
        "confirm" => Err(first(&[&message("message"), "Неверный код подтверждения"])),
        "trial_check" => Ok(json!({"available":transport_ok && data["available"].as_bool().unwrap_or(false)})),
        "trial" => {
            let server_status = message("status");
            let refused = matches!(server_status, "error" | "failed")
                || data["success"] == false || data["ok"] == false;
            if ok && data.is_object() && !refused {
                Ok(json!({}))
            } else {
                let reason = first(&[&message("message"), &message("detail"), &message("error")]);
                if !reason.is_empty() && status < 500 {
                    Err(reason)
                } else {
                    Err(format!("Не удалось активировать пробный период (HTTP {status})"))
                }
            }
        }
        "payment" if transport_ok => {
            let url = message("payment_url");
            if url.is_empty() {
                Err("Не удалось получить ссылку на оплату".to_owned())
            } else {
                Ok(json!({"url":url}))
            }
        }
        "payment" => Err(first(&[&message("message"), "Ошибка создания счета оплаты"])),
        _ => Err("Неизвестная операция аккаунта".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trial_reports_the_rejection_reason() {
        let response = |status, body| super::response("trial", &json!({
            "status": status, "transportOk": (200..300).contains(&status), "body": body
        }));
        let missing = r#"{"status":"error","message":"Клиент не найден в 3X-UI"}"#;
        assert_eq!(response(400, missing).unwrap_err(), "Клиент не найден в 3X-UI");
        assert_eq!(response(200, missing).unwrap_err(), "Клиент не найден в 3X-UI");
        assert!(response(500, "{}").unwrap_err().contains("HTTP 500"));
        assert!(response(200, r#"{"status":"ok","trial_claimed":true}"#).is_ok());
    }

    #[test]
    fn registration_keeps_the_api_contract() {
        let input = json!({"account":" a ","email":" e@example.com ","password":" p ","confirmation":" p "});
        let result = request("register", &input).unwrap();
        assert_eq!(result["body"]["email"], "e@example.com");
        assert_eq!(result["body"]["repeat_password"], " p ");
        assert!(request("register", &json!({"account":"a","email":"a","password":"x","confirmation":"y"})).is_err());
        let challenge = response("register", &json!({"status":202,"transportOk":true,
            "body":r#"{"status":"verification_required","challenge_id":"example"}"#})).unwrap();
        assert_eq!(challenge["challenge"], "example");
    }

    #[test]
    fn login_errors_and_payment_handling_are_compatible() {
        assert_eq!(response("login", &json!({"status":401,"transportOk":false})).unwrap_err(), "Неверный логин или пароль");
        let paid = response("payment", &json!({"status":200,"transportOk":true,"body":r#"{"payment_url":"https://example.org/pay"}"#})).unwrap();
        assert_eq!(paid["url"], "https://example.org/pay");
        let payment = request("payment", &json!({"account":"a","months":3,"promo":"  " })).unwrap();
        assert!(payment["query"].get("promo").is_none());
    }
}
