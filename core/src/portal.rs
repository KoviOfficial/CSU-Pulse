use crate::Temporary;
use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyInit, KeyIvInit};
use anyhow::{bail, ensure, Result};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use rand::Rng;
use regex::Regex;
use reqwest::{
    blocking::{Client, RequestBuilder, Response},
    cookie::{CookieStore, Jar},
    redirect::Policy,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::LazyLock;
use std::{io::Read, sync::Arc, time::Duration};
use url::Url;

const LOGIN: &str = "https://ca.csu.edu.cn/authserver/login";
const API: &str = "https://zhxg.csu.edu.cn/znzhxgpt";
const QUERY: &str = "queryKqDkbc";
#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Vault {
    pub username: String,
    pub password: String,
    pub token: String,
    pub cipher_key: String,
    pub cas_cookie: String,
    pub webhook_url: String,
    pub session_user: String,
}
impl Vault {
    pub fn valid(&self) -> bool {
        #[derive(Deserialize)]
        struct Claims {
            exp: f64,
        }
        self.token
            .split('.')
            .nth(1)
            .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
            .and_then(|b| serde_json::from_slice::<Claims>(&b).ok())
            .map(|v| v.exp)
            .is_some_and(|exp| exp > (chrono::Utc::now().timestamp() + 60) as f64)
    }
    pub fn configured(&self) -> bool {
        !self.username.is_empty() && !self.password.is_empty()
    }
    pub fn invalidate_unbound(&mut self) {
        if self.username.is_empty() || self.username != self.session_user || !self.configured() {
            self.token.clear();
            self.cipher_key.clear();
            self.cas_cookie.clear();
            self.session_user.clear();
        }
    }
}
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct AuthError(pub String);
fn random(n: usize, pool: &[u8]) -> String {
    let mut rng = rand::rngs::OsRng;
    (0..n)
        .map(|_| pool[rng.gen_range(0..pool.len())] as char)
        .collect()
}
fn seal(password: &str, salt: &str, prefix: &str, iv: &str) -> Result<String> {
    let input = format!("{prefix}{password}");
    macro_rules! encrypt {
        ($cipher:ty) => {
            cbc::Encryptor::<$cipher>::new_from_slices(salt.as_bytes(), iv.as_bytes())
                .map_err(|_| AuthError("认证参数无效".into()))?
                .encrypt_padded_vec_mut::<Pkcs7>(input.as_bytes())
        };
    }
    Ok(STANDARD.encode(match salt.len() {
        16 => encrypt!(aes::Aes128),
        24 => encrypt!(aes::Aes192),
        32 => encrypt!(aes::Aes256),
        _ => bail!(AuthError("认证参数无效".into())),
    }))
}
fn payload(data: &Value, key: &str) -> Result<String> {
    let k = key
        .as_bytes()
        .get(..8)
        .ok_or_else(|| AuthError("会话密钥过短".into()))?;
    Ok(hex::encode(
        ecb::Encryptor::<des::Des>::new(k.into())
            .encrypt_padded_vec_mut::<Pkcs7>(&serde_json::to_vec(data)?),
    ))
}
fn truth(v: &Value) -> bool {
    v == true || v == 1 || v == "1" || v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("true"))
}
fn code(v: &Value) -> String {
    v["code"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| v["code"].to_string())
}
fn param(url: &Url, name: &str) -> String {
    url.query_pairs()
        .chain(url::form_urlencoded::parse(
            url.fragment()
                .unwrap_or("")
                .trim_start_matches('?')
                .as_bytes(),
        ))
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}
fn credentials(u: &Url) -> bool {
    !param(u, "uid").is_empty() || !param(u, "token").is_empty()
}
fn safe(base: &Url, target: &str) -> Result<Url> {
    let mut u = base.join(target)?;
    if u.scheme() == "http" {
        let _ = u.set_scheme("https");
    }
    ensure!(
        u.scheme() == "https"
            && matches!(u.host_str(), Some("ca.csu.edu.cn" | "zhxg.csu.edu.cn"))
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none(),
        AuthError("认证跳转地址不受信任".into())
    );
    Ok(u)
}
// Compile fixed HTML patterns only if their respective page is encountered.
macro_rules! pattern {
    ($expr:literal) => {{
        static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new($expr).unwrap());
        &*RE
    }};
}
fn capture<'a>(body: &'a str, re: &Regex) -> &'a str {
    re.captures(body)
        .and_then(|m| m.get(1))
        .map(|s| s.as_str().trim())
        .unwrap_or_default()
}
fn field(body: &str, id: &str) -> String {
    let input = match id {
        "pwdEncryptSalt" => pattern!(r#"(?i)<input\b[^>]*\bid\s*=\s*['"]pwdEncryptSalt['"][^>]*>"#),
        "execution" => pattern!(r#"(?i)<input\b[^>]*\bid\s*=\s*['"]execution['"][^>]*>"#),
        _ => return String::new(),
    };
    input
        .find(body)
        .map(|tag| {
            capture(
                tag.as_str(),
                pattern!(r#"(?i)\bvalue\s*=\s*['"]([^'"]*)['"]"#),
            )
            .replace("&amp;", "&")
        })
        .unwrap_or_default()
}

// Parse the callback's quoted declarations without evaluating JavaScript.
// Only ASCII byte offsets are sliced, even when the surrounding page is UTF-8.
fn declarations(body: &str) -> (&str, &str) {
    let (mut uid, mut ticket) = (None, None);
    for (i, b) in body.bytes().enumerate() {
        let len = match b {
            b'v' | b'V' | b'l' | b'L' => 3,
            b'c' | b'C' => 5,
            _ => continue,
        };
        if i > 0
            && (body.as_bytes()[i - 1].is_ascii_alphanumeric() || body.as_bytes()[i - 1] == b'_')
        {
            continue;
        }
        let Some(word) = body.get(i..i + len) else {
            continue;
        };
        if !["var", "let", "const"]
            .iter()
            .any(|v| word.eq_ignore_ascii_case(v))
        {
            continue;
        }
        let rest = &body[i + len..];
        let declaration = rest.trim_start();
        if rest.len() == declaration.len() {
            continue;
        }
        let Some(name) = declaration.get(..3) else {
            continue;
        };
        let slot = if name.eq_ignore_ascii_case("uid") {
            &mut uid
        } else if name.eq_ignore_ascii_case("lzc") {
            &mut ticket
        } else {
            continue;
        };
        if slot.is_some() {
            continue;
        }
        let Some(rhs) = declaration[3..].trim_start().strip_prefix('=') else {
            continue;
        };
        let rhs = rhs.trim_start();
        let Some(quote @ ('\'' | '"')) = rhs.chars().next() else {
            continue;
        };
        if let Some((val, _)) = rhs[1..].split_once(quote) {
            *slot = Some(val.trim());
            if uid.is_some() && ticket.is_some() {
                break;
            }
        }
    }
    (uid.unwrap_or_default(), ticket.unwrap_or_default())
}
fn script(body: &str) -> Option<String> {
    let (uid, ticket) = declarations(body);
    if !uid.is_empty() {
        const BASE: &str = "https://zhxg.csu.edu.cn/znzhxgpt_h5/?";
        let mut dest = String::with_capacity(BASE.len() + uid.len() + ticket.len() + 16);
        dest.push_str(BASE);
        let mut query = url::form_urlencoded::Serializer::for_suffix(dest, BASE.len());
        for (key, value) in [("uid", uid), ("lzc", ticket)] {
            if value.contains("&amp;") {
                query.append_pair(key, &value.replace("&amp;", "&"));
            } else {
                query.append_pair(key, value);
            }
        }
        return Some(query.finish());
    }
    let mut first = None;
    for (location, re) in [
        (
            false,
            pattern!(r#"(https?://zhxg\.csu\.edu\.cn[^\s'"<>]+)"#),
        ),
        (
            true,
            pattern!(r#"location(?:\.href\s*=\s*|\.replace\s*\(\s*)['"]([^'"]+)['"]"#),
        ),
    ] {
        for m in re.captures_iter(body) {
            let t = m[1].replace("&amp;", "&");
            if t.contains("uid=") || t.contains("token=") {
                return Some(t);
            }
            if location && first.is_none() {
                first = Some(t)
            }
        }
    }
    first
}
fn send(req: RequestBuilder) -> Result<Response> {
    let res = req.send().map_err(|e| e.without_url())?;
    let status = res.status().as_u16();
    if status >= 500 || matches!(status, 408 | 429) {
        bail!(Temporary::Service(status))
    }
    Ok(res)
}
fn read(res: Response) -> Result<String> {
    let mut body = String::new();
    res.take(131073).read_to_string(&mut body)?;
    ensure!(body.len() <= 131072, "响应过长");
    Ok(body)
}
fn client() -> reqwest::blocking::ClientBuilder {
    Client::builder().timeout(Duration::from_secs(20)).user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36").redirect(Policy::none())
}
fn follow(c: &Client, mut url: Url) -> Result<(Url, String)> {
    for _ in 0..12 {
        if credentials(&url) {
            return Ok((url, String::new()));
        }
        let res = send(c.get(url.clone()))?;
        ensure!(
            !res.status().is_server_error(),
            "认证服务异常 {}",
            res.status()
        );
        if let Some(loc) = res.headers().get("location") {
            url = safe(&url, loc.to_str()?)?;
            continue;
        }
        let body = read(res)?;
        if let Some(t) = script(&body) {
            url = safe(&url, &t)?
        } else {
            return Ok((url, body));
        }
    }
    bail!(Temporary::Response)
}
fn authenticate(v: &Vault) -> Result<(Url, String)> {
    let jar = Arc::new(Jar::default());
    let entry = Url::parse_with_params(
        LOGIN,
        &[(
            "service",
            "https://zhxg.csu.edu.cn/fdcwonsun/caslogin_h5.jsp",
        )],
    )?;
    for pair in v
        .cas_cookie
        .split(';')
        .map(str::trim)
        .filter(|s| s.contains('='))
    {
        jar.add_cookie_str(&format!("{pair}; Path=/; Secure"), &entry)
    }
    let c = client().cookie_provider(jar.clone()).build()?;
    let (mut callback, body) = follow(&c, entry.clone())?;
    if !credentials(&callback) {
        ensure!(
            !v.username.is_empty() && !v.password.is_empty(),
            AuthError("请重新登录".into())
        );
        let salt = field(&body, "pwdEncryptSalt");
        let execution = field(&body, "execution");
        ensure!(
            !salt.is_empty() && !execution.is_empty(),
            Temporary::Response
        );
        let cap = read(send(
            c.get("https://ca.csu.edu.cn/authserver/checkNeedCaptcha.htl")
                .query(&[("username", &v.username)]),
        )?)?;
        let status: Value = serde_json::from_str(&cap).map_err(|_| Temporary::Response)?;
        if truth(&status["isNeed"]) {
            bail!(AuthError(
                "需要验证码，请在学校页面完成验证，再回到应用验证登录".into()
            ))
        }
        ensure!(
            matches!(status.get("isNeed"),Some(x) if x==false || x==0 || x=="0" || x=="false"),
            Temporary::Response
        );
        let pool = b"ABCDEFGHJKMNPQRSTWXYZabcdefhijkmnprstwxyz2345678";
        let password = seal(&v.password, &salt, &random(64, pool), &random(16, pool))?;
        let res = send(
            c.post(entry.clone())
                .header("Origin", "https://ca.csu.edu.cn")
                .header("Referer", entry.as_str())
                .form(&[
                    ("username", v.username.as_str()),
                    ("password", &password),
                    ("captcha", ""),
                    ("_eventId", "submit"),
                    ("cllt", "userNameLogin"),
                    ("dllt", "generalLogin"),
                    ("lt", ""),
                    ("execution", &execution),
                    ("rememberMe", "true"),
                ]),
        )?;
        if let Some(loc) = res.headers().get("location") {
            callback = follow(&c, safe(&entry, loc.to_str()?)?)?.0
        } else {
            let body = read(res)?;
            let tip = capture(
                &body,
                pattern!(r#"(?is)id=['"]showErrorTip['"][^>]*>\s*(?:<span[^>]*>)?([^<]+)"#),
            );
            if tip.is_empty() {
                bail!(Temporary::Response)
            }
            bail!(AuthError("登录未通过，请检查凭据或手动验证".into()))
        }
    }
    let cookies = jar
        .cookies(&entry)
        .and_then(|s| s.to_str().ok().map(str::to_owned))
        .unwrap_or_default();
    Ok((callback, cookies))
}
fn twice(s: &str) -> String {
    let enc = |s: &str| {
        url::form_urlencoded::byte_serialize(s.as_bytes())
            .collect::<String>()
            .replace('+', "%20")
            .replace("%7E", "~")
            .replace('*', "%2A")
    };
    enc(&enc(s))
}
pub struct Portal<'a> {
    pub vault: &'a mut Vault,
    http: Client,
    trace: &'a dyn Fn(&str),
}
impl<'a> Portal<'a> {
    pub fn new(vault: &'a mut Vault, trace: &'a dyn Fn(&str)) -> Result<Self> {
        Ok(Self {
            vault,
            http: client().build()?,
            trace,
        })
    }
    fn post(&self, path: &str, data: &Value, token: &str) -> Result<Value> {
        let res = send(
            self.http
                .post(format!("{API}/{path}"))
                .header("token", token)
                .header("Content-Type", "application/json;charset=UTF-8")
                .body(serde_json::to_vec(data)?),
        )?;
        if matches!(res.status().as_u16(), 400 | 401 | 403) {
            return Ok(json!({"code":401}));
        }
        ensure!(res.status().is_success(), "业务请求失败 {}", res.status());
        Ok(serde_json::from_str(&read(res)?)?)
    }
    pub fn refresh(&mut self) -> Result<()> {
        (self.trace)("正在验证统一身份认证会话");
        let (u, cookie) = authenticate(self.vault)?;
        let mut token = param(&u, "token");
        let mut key = param(&u, "casual");
        if token.is_empty() {
            let uid = param(&u, "uid");
            ensure!(!uid.is_empty(), Temporary::Response);
            key = random(
                16,
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
            );
            let reply=self.post("basesys/rbac-yh/login-other",&json!({"tyrzpt":"1","channeld":"1","yhzh":twice(&uid),"lzc":twice(&param(&u,"lzc")),"caasual":key}),"")?;
            if code(&reply) == "401" {
                bail!(AuthError("认证被拒，请重新验证".into()))
            }
            token = reply["data"]["token"].as_str().unwrap_or_default().into()
        }
        ensure!(!token.is_empty() && key.len() >= 8, Temporary::Response);
        self.vault.session_user.clone_from(&self.vault.username);
        self.vault.token = token;
        self.vault.cipher_key = key;
        self.vault.cas_cookie = cookie;
        Ok(())
    }
    fn rpc(&mut self, name: &str, data: Value) -> Result<Value> {
        for attempt in 0..2 {
            let reply = self.post(
                &format!("qxj/qxj-padkglxx/{name}"),
                &Value::String(payload(&data, &self.vault.cipher_key)?),
                &self.vault.token,
            )?;
            match code(&reply).as_str() {
                "200" => return Ok(reply["data"].clone()),
                "203" | "2031" | "401" if attempt == 0 => self.refresh()?,
                "203" | "2031" | "401" => bail!(AuthError("业务会话失效，请重新验证".into())),
                _ => bail!(Temporary::Response),
            }
        }
        unreachable!()
    }
    pub fn punch(&mut self, (lon, lat): (f64, f64)) -> Result<String> {
        ensure!(
            self.vault.configured(),
            AuthError("请先保存账号密码".into())
        );
        self.vault.invalidate_unbound();
        if !self.vault.valid() || self.vault.cipher_key.len() < 8 {
            self.refresh()?
        }
        checkin(lon, lat, self.trace, |name, data| self.rpc(name, data))
    }
}

fn checkin(
    lon: f64,
    lat: f64,
    trace: &dyn Fn(&str),
    mut rpc: impl FnMut(&str, Value) -> Result<Value>,
) -> Result<String> {
    trace("正在查询今日状态");
    let query = json!({"paramsData":{"dklb":"PA"}});
    let d = rpc(QUERY, query.clone())?;
    let batch = match quota(&d)? {
        Quota::Complete(msg) => return Ok(msg.into()),
        Quota::Submit(batch) => batch,
    };
    trace("正在提交平安打卡");
    rpc("xspadk", json!({"jd":lon,"wd":lat,"dkbc":batch,"dkdz":""}))?;
    trace("正在回查服务端记录");
    ensure!(
        truth(&rpc(QUERY, query)?["sfydk"]),
        "已提交，等待服务端确认"
    );
    Ok("学校系统已确认打卡成功".into())
}
#[derive(Debug, PartialEq)]
enum Quota<'a> {
    Complete(&'static str),
    Submit(&'a str),
}
fn quota(d: &Value) -> Result<Quota<'_>> {
    ensure!(!d.is_null(), Temporary::Batch);
    if truth(&d["sfydk"]) {
        return Ok(Quota::Complete("今日已完成平安打卡"));
    }
    if truth(&d["sfmdk"]) {
        return Ok(Quota::Complete("今日免打卡"));
    }
    ensure!(d["kdk"].is_null() || truth(&d["kdk"]), Temporary::Window);
    Ok(Quota::Submit(
        d["dkbc"]
            .as_str()
            .filter(|b| !b.is_empty())
            .ok_or(Temporary::Batch)?,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn submit_needs_confirmation() -> Result<()> {
        for confirmed in [false, true] {
            let mut calls = vec![];
            let result = checkin(110., 28., &|_| {}, |name, data| {
                calls.push(name.to_owned());
                match calls.len() {
                    1 => Ok(json!({"dkbc":"fixture","kdk":true})),
                    2 => {
                        assert_eq!(data["dkbc"], "fixture");
                        Ok(Value::Null)
                    }
                    3 => Ok(json!({"sfydk":confirmed})),
                    _ => panic!("unexpected RPC"),
                }
            });
            assert_eq!(result.is_ok(), confirmed);
            assert_eq!(calls, [QUERY, "xspadk", QUERY]);
        }
        let mut count = 0;
        checkin(110., 28., &|_| {}, |_, _| {
            count += 1;
            Ok(json!({"sfydk":1}))
        })?;
        assert_eq!(count, 1);
        Ok(())
    }
    #[test]
    fn compatible_ciphers() -> Result<()> {
        assert_eq!(
            payload(&json!({"paramsData":{"dklb":"PA"}}), "PulseKey2026ABCD")?,
            "d60b94d945c69151042e9de9b8daf39fdb7b91a88f399ab936ee2b6d0baa7d7b"
        );
        assert_eq!(seal("Pass#2027","PulseSalt1234567",&"A".repeat(64),"0123456789abcdef")?,"7VQ9mqovNo5JLR3Urb+1A2PpVuO76Ukzs6hVRVg3fLlveZ4NTtk8fBXVJD1hYlWtzTj7yfcGA7c099fDHC1gHdOwzHGQiYKg4Tb2wb/FnsY=");
        assert!(payload(&Value::Null, "short").is_err());
        Ok(())
    }
    #[test]
    fn redirects() -> Result<()> {
        let login = Url::parse(LOGIN)?;
        for bad in [
            "https://example.org",
            "//ca.csu.edu.cn.example.org",
            "https://ca.csu.edu.cn:444",
            "javascript:alert(1)",
        ] {
            assert!(safe(&login, bad).is_err())
        }
        assert_eq!(safe(&login, "/ok")?.path(), "/ok");
        let dest = script("var uid = '123'; let lzc='tk+9=';").unwrap();
        assert_eq!(param(&safe(&login, &dest)?, "lzc"), "tk+9=");
        assert_eq!(twice("tk+9="), "tk%252B9%253D");
        assert_eq!(
            field("<input value='v&amp;b' id='execution'>", "execution"),
            "v&b"
        );
        assert_eq!(
            script("window.location.replace('/next')").as_deref(),
            Some("/next")
        );
        Ok(())
    }
    #[test]
    fn quota_rules() -> Result<()> {
        for done in [json!(1), json!("1"), json!(true), json!("TRUE")] {
            assert!(matches!(quota(&json!({"sfydk":done}))?, Quota::Complete(_)))
        }
        assert!(matches!(quota(&json!({"sfmdk":true}))?, Quota::Complete(_)));
        assert_eq!(quota(&json!({"kdk":"1","dkbc":"a"}))?, Quota::Submit("a"));
        assert!(quota(&json!({"kdk":0,"dkbc":"a"}))
            .unwrap_err()
            .is::<Temporary>());
        assert!(quota(&json!({})).is_err());
        assert_eq!(code(&json!({"code":200})), "200");
        Ok(())
    }
    #[test]
    fn expiry_margin() {
        for (secs, valid) in [(30, false), (120, true)] {
            let claims = json!({"exp":chrono::Utc::now().timestamp()+secs});
            let token = format!("x.{}.y", URL_SAFE_NO_PAD.encode(claims.to_string()));
            assert_eq!(
                Vault {
                    token,
                    ..Default::default()
                }
                .valid(),
                valid
            )
        }
    }
}

#[test]
fn transient_quota() {
    for v in [Value::Null, json!({}), json!({"kdk":false})] {
        assert!(quota(&v).unwrap_err().is::<Temporary>())
    }
}

#[test]
fn callback_variants() -> Result<()> {
    for body in [
        "中文<script>const LZC=\"a+b=&amp;一\"; LET UID = '学生 42';</script>",
        "var uid='学生 42';var lzc='a+b=&amp;一';",
    ] {
        let u = Url::parse(&script(body).unwrap())?;
        assert_eq!(param(&u, "uid"), "学生 42");
        assert_eq!(param(&u, "lzc"), "a+b=&一");
    }
    assert_eq!(
        declarations("myvar uid='foo';var uidx='other';var uid='ok'"),
        ("ok", "")
    );
    assert_eq!(
        script("var uid='';location.href='/login'").as_deref(),
        Some("/login")
    );
    assert_eq!(script("var uid='unfinished"), None);
    assert_eq!(
        field(
            "<INPUT value=\"test\" id='pwdEncryptSalt'>",
            "pwdEncryptSalt"
        ),
        "test"
    );
    Ok(())
}
