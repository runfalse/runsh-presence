use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use std::{fs::{self,File,OpenOptions},io::{self,Read,Write},os::windows::io::AsRawHandle,path::{Path,PathBuf},sync::{Arc,atomic::{AtomicBool,AtomicU64,Ordering}},thread,time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
use windows_sys::Win32::{Foundation::{CloseHandle,INVALID_HANDLE_VALUE},System::{Diagnostics::ToolHelp::{CreateToolhelp32Snapshot,Process32FirstW,Process32NextW,PROCESSENTRY32W,TH32CS_SNAPPROCESS},Pipes::PeekNamedPipe},Storage::FileSystem::{MoveFileExW,MOVEFILE_REPLACE_EXISTING,MOVEFILE_WRITE_THROUGH}};
use windows_sys::Win32::Networking::WinHttp::*;
pub fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
fn timestamp()->u64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(default,rename_all="camelCase")]
pub struct Config{
 pub application_id:String,pub mode:String,pub project:String,pub image_key:String,pub image_text:String,pub portfolio_url:String,pub github_url:String,pub telegram_url:String,pub promo_label:String,pub promo_url:String,pub custom_details:String,pub custom_state:String,pub show_timer:bool,pub enabled:bool
}
impl Default for Config{fn default()->Self{Self{application_id:String::new(),mode:"auto".into(),project:"Fullstack development".into(),image_key:"runfalse".into(),image_text:"RUNSH.PW".into(),portfolio_url:String::new(),github_url:String::new(),telegram_url:String::new(),promo_label:String::new(),promo_url:String::new(),custom_details:"Custom Rich Presence".into(),custom_state:"RUNSH.PW".into(),show_timer:true,enabled:true}}}
impl Config{
 pub fn read(path:&Path)->Result<Self,Box<dyn std::error::Error>>{let s=fs::read_to_string(path)?;Ok(serde_json::from_str(s.trim_start_matches('\u{feff}'))?)}
 pub fn save(&self,path:&Path)->Result<(),Box<dyn std::error::Error>>{let temp=path.with_extension("rust-new");fs::write(&temp,serde_json::to_string_pretty(self)?)?;let a=wide(&temp.to_string_lossy());let b=wide(&path.to_string_lossy());if unsafe{MoveFileExW(a.as_ptr(),b.as_ptr(),MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH)}==0{return Err(io::Error::last_os_error().into());}Ok(())}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Mode{Code,Game,Idle,Custom}
impl Mode{pub fn from_config(c:&Config)->Option<Self>{match c.mode.as_str(){"code"=>Some(Self::Code),"game"=>Some(Self::Game),"idle"=>Some(Self::Idle),"custom"=>Some(Self::Custom),_=>None}}}
pub fn detect_mode()->Mode{unsafe{
 let snap=CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0);if snap==INVALID_HANDLE_VALUE{return Mode::Idle;}
 let mut entry:PROCESSENTRY32W=std::mem::zeroed();entry.dwSize=std::mem::size_of::<PROCESSENTRY32W>() as u32;let mut code=false;let mut game=false;
 if Process32FirstW(snap,&mut entry)!=0{loop{let n=String::from_utf16_lossy(&entry.szExeFile[..entry.szExeFile.iter().position(|&x|x==0).unwrap_or(entry.szExeFile.len())]).to_ascii_lowercase();match n.as_str(){"gta5.exe"|"gta5_enhanced.exe"|"majestic multiplayer.exe"=>game=true,"code.exe"|"cursor.exe"|"codex.exe"=>code=true,_=>{}}if Process32NextW(snap,&mut entry)==0{break;}}}CloseHandle(snap);if game{Mode::Game}else if code{Mode::Code}else{Mode::Idle}
}}
fn bounded(s:&str,n:usize)->String{s.chars().take(n).collect()}
pub fn valid_https(s:&str)->bool{s.starts_with("https://")&&s.len()>8&&!s[8..].split('/').next().unwrap_or("").contains('@')&&!s.chars().any(|c|c.is_whitespace())}
pub fn activity(c:&Config,mode:Mode,start:u64,now:u64,online:Option<u32>)->Value{
 let phase=((now.saturating_sub(start)/60)%4) as usize;
 let (details,state)=match mode{
 Mode::Code=>(["> build. ship. repeat.","> turning ideas into code","> less noise, more logic","> work in progress_"][phase].to_string(),c.project.clone()),
 Mode::Game=>("Majestic RP".into(),online.map(|x|format!("Memphis | Online: {} players",x)).unwrap_or_else(||"Memphis | Majestic RP".into())),
 Mode::Idle=>(["> runfalse // system online","> code is a form of art","> no noise, just signal","> awaiting next command_"][phase].into(),"Fullstack developer".into()),
 Mode::Custom=>(c.custom_details.clone(),c.custom_state.clone())
 };
 let mut a=json!({"details":bounded(&details,128),"state":bounded(&state,128),"assets":{"large_image":if c.image_key.is_empty(){"runfalse"}else{&c.image_key},"large_text":bounded(if c.image_text.is_empty(){"RUNSH.PW"}else{&c.image_text},128)},"instance":false});
 if c.show_timer{a["timestamps"]=json!({"start":start});}
 let mut buttons=Vec::new();for(label,url) in [(c.promo_label.as_str(),c.promo_url.as_str()),("Portfolio",c.portfolio_url.as_str()),("GitHub",c.github_url.as_str()),("Telegram",c.telegram_url.as_str())] {if !label.is_empty()&&valid_https(url){buttons.push(json!({"label":bounded(label,32),"url":bounded(url,512)}));}if buttons.len()==2{break;}}
 if !buttons.is_empty(){a["buttons"]=json!(buttons);}a
}
pub fn parse_memphis(s:&str)->Option<u32>{let i=s.find(">Memphis<span")?;let section=s.get(i..s.len().min(i+1800)).unwrap_or(&s[i..]);let start=section.find("aria-label=\"")?+12;let value=section.get(start..)?.split('"').next()?;let n=value.chars().filter(|c|!c.is_whitespace()).collect::<String>().parse::<u32>().ok()?;if n<=50000{Some(n)}else{None}}
pub fn http_get(url:&str,max:usize)->io::Result<Vec<u8>>{
 let rest=url.strip_prefix("https://").ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"HTTPS required"))?;
 let (host,path)=rest.split_once('/').map(|(h,p)|(h,format!("/{}",p))).unwrap_or((rest,"/".into()));if host.is_empty()||host.contains('@')||host.contains(':'){return Err(io::Error::new(io::ErrorKind::InvalidInput,"invalid host"));}
 unsafe{
  struct H(*mut std::ffi::c_void);impl Drop for H{fn drop(&mut self){unsafe{if !self.0.is_null(){WinHttpCloseHandle(self.0);}}}}
  let agent=wide("RUNSH.PW Presence Rust");let session=H(WinHttpOpen(agent.as_ptr(),WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,std::ptr::null(),std::ptr::null(),0));if session.0.is_null(){return Err(io::Error::last_os_error());}
  WinHttpSetTimeouts(session.0,3000,3500,3500,5000);
  let hostw=wide(host);let conn=H(WinHttpConnect(session.0,hostw.as_ptr(),443,0));if conn.0.is_null(){return Err(io::Error::last_os_error());}
  let verb=wide("GET");let pathw=wide(&path);let req=H(WinHttpOpenRequest(conn.0,verb.as_ptr(),pathw.as_ptr(),std::ptr::null(),std::ptr::null(),std::ptr::null(),WINHTTP_FLAG_SECURE));if req.0.is_null(){return Err(io::Error::last_os_error());}
  let mut policy=WINHTTP_OPTION_REDIRECT_POLICY_NEVER;WinHttpSetOption(req.0,WINHTTP_OPTION_REDIRECT_POLICY,&mut policy as *mut _ as *const _,4);
  if WinHttpSendRequest(req.0,std::ptr::null(),0,std::ptr::null(),0,0,0)==0||WinHttpReceiveResponse(req.0,std::ptr::null_mut())==0{return Err(io::Error::last_os_error());}
  let mut status=0u32;let mut len=4u32;if WinHttpQueryHeaders(req.0,WINHTTP_QUERY_STATUS_CODE|WINHTTP_QUERY_FLAG_NUMBER,std::ptr::null(),&mut status as *mut _ as *mut _,&mut len,std::ptr::null_mut())==0||status!=200{return Err(io::Error::new(io::ErrorKind::Other,format!("HTTP {}",status)));}
  let mut bytes=Vec::new();let mut buf=[0u8;16384];loop{let mut n=0;if WinHttpReadData(req.0,buf.as_mut_ptr() as *mut _,buf.len() as u32,&mut n)==0{return Err(io::Error::last_os_error());}if n==0{break;}if bytes.len()+n as usize>max{return Err(io::Error::new(io::ErrorKind::InvalidData,"response is too large"));}bytes.extend_from_slice(&buf[..n as usize]);}Ok(bytes)
 }
}
pub fn encode(op:u32,data:&Value)->Vec<u8>{let p=serde_json::to_vec(data).unwrap_or_default();let mut out=Vec::with_capacity(8+p.len());out.extend(op.to_le_bytes());out.extend((p.len() as u32).to_le_bytes());out.extend(p);out}
pub fn decode(buf:&mut Vec<u8>)->io::Result<Vec<(u32,Value)>>{let mut out=Vec::new();loop{if buf.len()<8{break;}let op=u32::from_le_bytes(buf[0..4].try_into().unwrap());let n=u32::from_le_bytes(buf[4..8].try_into().unwrap()) as usize;if n>1024*1024{return Err(io::Error::new(io::ErrorKind::InvalidData,"oversize frame"));}if buf.len()<n+8{break;}let v=serde_json::from_slice(&buf[8..8+n]).map_err(|e|io::Error::new(io::ErrorKind::InvalidData,e))?;buf.drain(..8+n);out.push((op,v));}Ok(out)}
pub struct Ipc{f:File,buf:Vec<u8>}
impl Ipc{
 fn send(&mut self,op:u32,v:&Value)->io::Result<()>{self.f.write_all(&encode(op,v))}
 fn poll(&mut self)->io::Result<Vec<(u32,Value)>>{let mut available=0u32;let ok=unsafe{PeekNamedPipe(self.f.as_raw_handle() as _,std::ptr::null_mut(),0,std::ptr::null_mut(),&mut available,std::ptr::null_mut())};if ok==0{return Err(io::Error::last_os_error());}if available>0{let mut chunk=vec![0;available.min(65536) as usize];let n=self.f.read(&mut chunk)?;if n==0{return Err(io::ErrorKind::UnexpectedEof.into());}self.buf.extend_from_slice(&chunk[..n]);}let frames=decode(&mut self.buf)?;for (op,v) in &frames{if *op==3{self.send(4,v)?;}else if *op==2{return Err(io::Error::new(io::ErrorKind::ConnectionAborted,"Discord closed"));}}Ok(frames)}
 fn connect(id:&str,stop:&AtomicBool)->Option<Self>{for i in 0..10{if stop.load(Ordering::Relaxed){return None;}let p=format!(r"\\?\pipe\discord-ipc-{}",i);if let Ok(f)=OpenOptions::new().read(true).write(true).open(p){let mut ipc=Self{f,buf:Vec::new()};if ipc.send(0,&json!({"v":1,"client_id":id})).is_err(){continue;}let end=Instant::now()+Duration::from_secs(2);while Instant::now()<end&&!stop.load(Ordering::Relaxed){match ipc.poll(){Ok(frames) => {if frames.iter().any(|(_,v)|v["evt"]=="READY"){return Some(ipc);}},Err(_)=>break,}thread::sleep(Duration::from_millis(50));}}}None}
 fn set(&mut self,a:Value)->io::Result<()>{static N:AtomicU64=AtomicU64::new(0);let nonce=format!("{}-{}-{}",std::process::id(),timestamp(),N.fetch_add(1,Ordering::Relaxed));self.send(1,&json!({"cmd":"SET_ACTIVITY","args":{"pid":std::process::id(),"activity":a},"nonce":nonce}))}
}
fn log(base:&Path,line:&str){let p=base.join("rust-ack.log");if fs::metadata(&p).map(|m|m.len()>65536).unwrap_or(false){let _=fs::write(&p,"");}if let Ok(mut f)=OpenOptions::new().append(true).create(true).open(p){let _=writeln!(f,"{} {}",timestamp(),line);}}
pub fn worker(base:PathBuf,stop:Arc<AtomicBool>,restart:Arc<AtomicBool>){
 let path=base.join("config.json");let mut conn:Option<Ipc>=None;let mut current_id=String::new();let mut mode=Mode::Idle;let mut start=timestamp();let mut last=Value::Null;let mut next_update=Instant::now();let mut next_connect=Instant::now();let mut next_online=Instant::now();let mut online=None;
 while !stop.load(Ordering::Relaxed){
  if restart.swap(false,Ordering::Relaxed){if let Some(mut c)=conn.take(){let _=c.set(Value::Null);}next_connect=Instant::now();next_update=Instant::now();last=Value::Null;}
  if let Some(ipc)=conn.as_mut(){match ipc.poll(){Ok(frames)=>for (_,v) in frames{if v["cmd"]=="SET_ACTIVITY"&&v["evt"].is_null(){log(&base,"Discord acknowledged SET_ACTIVITY");}else if v["evt"]=="ERROR"{log(&base,"Discord RPC error");}},Err(_)=>{conn=None;last=Value::Null;next_connect=Instant::now()+Duration::from_secs(2);}}}
  if Instant::now()>=next_update{next_update=Instant::now()+Duration::from_secs(5);
   if let Ok(cfg)=Config::read(&path){if !cfg.enabled{if let Some(mut ipc)=conn.take(){let _=ipc.set(Value::Null);}thread::sleep(Duration::from_millis(500));continue;}
    if current_id!=cfg.application_id{if let Some(mut ipc)=conn.take(){let _=ipc.set(Value::Null);}current_id=cfg.application_id.clone();next_connect=Instant::now();last=Value::Null;}
    if conn.is_none()&&Instant::now()>=next_connect{conn=Ipc::connect(&cfg.application_id,&stop);next_connect=Instant::now()+Duration::from_secs(15);last=Value::Null;}
    if conn.is_some(){let m=Mode::from_config(&cfg).unwrap_or_else(detect_mode);if m!=mode{mode=m;start=timestamp();}if mode==Mode::Game&&Instant::now()>=next_online{next_online=Instant::now()+Duration::from_secs(120);online=http_get("https://wiki.majestic-rp.ru/ru/servers/",2*1024*1024).ok().and_then(|b|parse_memphis(&String::from_utf8_lossy(&b)));}let a=activity(&cfg,mode,start,timestamp(),online);if a!=last{if let Some(ipc)=conn.as_mut(){if ipc.set(a.clone()).is_ok(){last=a;}else{conn=None;next_connect=Instant::now()+Duration::from_secs(5);}}}}
   }
  }thread::sleep(Duration::from_millis(200));
 }
 if let Some(mut ipc)=conn{let _=ipc.set(Value::Null);thread::sleep(Duration::from_millis(150));}
}
#[cfg(test)]mod tests{use super::*;#[test]fn custom(){let mut c=Config::default();c.custom_details="hello".into();c.custom_state="demo".into();c.show_timer=false;c.promo_label="Promo".into();c.promo_url="https://example.com".into();let a=activity(&c,Mode::Custom,1,1,None);assert_eq!(a["details"],"hello");assert!(a["timestamps"].is_null());assert_eq!(a["buttons"][0]["label"],"Promo");}#[test]fn decoder(){let a=encode(1,&json!({"test":true}));let mut buf=a[..9].to_vec();assert!(decode(&mut buf).unwrap().is_empty());buf.extend_from_slice(&a[9..]);assert_eq!(decode(&mut buf).unwrap()[0].1["test"],true);}#[test]fn online(){assert_eq!(parse_memphis(r#">Memphis<span aria-label="2 177">"#),Some(2177));}#[test]fn game_title(){let a=activity(&Config::default(),Mode::Game,1,1,Some(12));assert_eq!(a["details"],"Majestic RP");assert_eq!(a["state"],"Memphis | Online: 12 players");}#[test]fn mode_and_timer(){let c=Config::default();assert_eq!(activity(&c,Mode::Code,5,5,None)["timestamps"]["start"],5);assert!(Mode::from_config(&c).is_none());}}
