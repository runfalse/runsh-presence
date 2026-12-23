#![windows_subsystem = "windows"]
mod core;
use core::{Config,Mode,wide};
use std::{path::{Path,PathBuf},ptr::{null,null_mut},sync::{Arc,atomic::{AtomicBool,Ordering},mpsc},thread,time::Instant,io::Cursor,collections::HashMap};
use windows_sys::Win32::{Foundation::*,Graphics::Gdi::*,System::{LibraryLoader::GetModuleHandleW,Threading::{CreateMutexW,ReleaseMutex}},UI::{WindowsAndMessaging::*,Shell::*,Controls::*}};
use image::{AnimationDecoder,ImageReader,codecs::gif::GifDecoder,imageops::FilterType};
const TRAY_MSG:u32=WM_APP+10; const TRAY_ID:u32=1;
const MENU_SETTINGS:u16=101; const MENU_RESTART:u16=102; const MENU_EXIT:u16=103;
const MODE_BASE:u16=200;const SAVE:u16=210;const CANCEL:u16=211;const REFRESH:u16=212;const MINIMIZE:u16=213;const CLOSE:u16=214;const TIMER:u16=215;
const DETAIL:u16=301;const STATE:u16=302;const PROJECT:u16=303;const IMAGE:u16=304;const HOVER:u16=305;const LABEL:u16=306;const URL:u16=307;
const FIELDS:[(u16,&str,i32);7]=[(DETAIL,"Заголовок в своём режиме",242),(STATE,"Подпись в своём режиме",303),(PROJECT,"Название проекта (код)",364),(IMAGE,"Изображение: HTTPS-ссылка или ключ Discord",455),(HOVER,"Подсказка изображения",516),(LABEL,"Название кнопки",652),(URL,"HTTPS-ссылка (пусто — без кнопки)",713)];
const MODES:[&str;5]=["auto","custom","code","game","idle"];
const MODE_LABELS:[&str;5]=["Авто","Свой","Код","Игра","Отдых"];
fn rgb(r:u8,g:u8,b:u8)->u32{r as u32|((g as u32)<<8)|((b as u32)<<16)}
fn bg()->u32{rgb(11,12,15)}fn panel()->u32{rgb(21,23,28)}fn field()->u32{rgb(29,31,37)}fn muted()->u32{rgb(154,158,168)}fn fg()->u32{rgb(243,244,246)}fn accent()->u32{rgb(255,84,46)}fn border()->u32{rgb(53,56,63)}
struct Preview{frames:Vec<Vec<u8>>,idx:usize}
impl Preview{
 fn get(bytes:Vec<u8>)->Result<Self,String>{
  if bytes.len()>4*1024*1024{return Err("Изображение больше 4 МБ".into());}
  let format=image::guess_format(&bytes).map_err(|e|e.to_string())?;
  let mut frames=Vec::new();let add=|frames:&mut Vec<Vec<u8>>,img:image::RgbaImage|{let resized=image::imageops::resize(&img,94,94,FilterType::Triangle);let mut data=Vec::with_capacity(94*94*4);for p in resized.pixels(){let a=p[3] as u16;let blend=|v:u8,b:u8|((v as u16*a+b as u16*(255-a))/255)as u8;data.extend_from_slice(&[blend(p[2],15),blend(p[1],12),blend(p[0],11),0]);}frames.push(data);};
  if format==image::ImageFormat::Gif{let decoder=GifDecoder::new(Cursor::new(&bytes)).map_err(|e|e.to_string())?;for f in decoder.into_frames().take(80){let f=f.map_err(|e|e.to_string())?;if f.buffer().width()>4096||f.buffer().height()>4096{return Err("Слишком большое разрешение".into());}add(&mut frames,f.into_buffer());}}
  else{let reader=ImageReader::with_format(Cursor::new(bytes),format);let img=reader.decode().map_err(|e|e.to_string())?;if img.width()>4096||img.height()>4096{return Err("Слишком большое разрешение".into());}add(&mut frames,img.into_rgba8());}
  if frames.is_empty(){return Err("Нет кадров".into());}Ok(Self{frames,idx:0})
 }
}
struct App{base:PathBuf,config:Config,root:HWND,settings:HWND,controls:HashMap<u16,HWND>,mode:usize,show_timer:bool,font:HFONT,small:HFONT,big:HFONT,edit_brush:HBRUSH,icon:HICON,scale:f32,preview:Option<Preview>,preview_result:Option<mpsc::Receiver<Result<Preview,String>>>,preview_notice:String,app_label:String,name_result:Option<mpsc::Receiver<String>>,opened:Instant,last_second:u64,stop:Arc<AtomicBool>,restart:Arc<AtomicBool>}
impl App{
 fn px(&self,n:i32)->i32{(n as f32*self.scale).round() as i32}
 fn rect(&self,x:i32,y:i32,w:i32,h:i32)->RECT{RECT{left:self.px(x),top:self.px(y),right:self.px(x+w),bottom:self.px(y+h)}}
 fn control(&self,id:u16)->HWND{*self.controls.get(&id).unwrap_or(&null_mut())}
 fn get(&self,id:u16)->String{unsafe{let h=self.control(id);if h.is_null(){return String::new();}let n=GetWindowTextLengthW(h);let mut b=vec![0u16;n as usize+1];let n=GetWindowTextW(h,b.as_mut_ptr(),b.len() as i32);String::from_utf16_lossy(&b[..n.max(0) as usize])}}
 fn draft(&self)->Config{let mut c=self.config.clone();c.mode=MODES[self.mode].into();c.custom_details=self.get(DETAIL);c.custom_state=self.get(STATE);c.project=self.get(PROJECT);c.image_key=self.get(IMAGE);c.image_text=self.get(HOVER);c.promo_label=self.get(LABEL);c.promo_url=self.get(URL);c.show_timer=self.show_timer;c}
 fn log(&self,txt:&str){let _=std::fs::write(self.base.join("rust-ui-status.txt"),txt);}
 fn default_preview(&mut self){self.preview=if self.config.image_key.starts_with("https://runsh.pw/presence/")||self.config.image_key=="runfalse"{std::fs::read(self.base.join("runsh-pw.gif")).ok().and_then(|b|Preview::get(b).ok())}else{None};}
 unsafe fn child(&mut self,parent:HWND,id:u16,kind:&str,label:&str,x:i32,y:i32,w:i32,h:i32,style:u32){
  let instance=GetModuleHandleW(null());let name=wide(kind);let text=wide(label);
  let hwnd=CreateWindowExW(0,name.as_ptr(),text.as_ptr(),WS_CHILD|WS_VISIBLE|WS_TABSTOP|style,self.px(x),self.px(y),self.px(w),self.px(h),parent,id as usize as HMENU,instance,null_mut());
  SendMessageW(hwnd,WM_SETFONT,self.font as WPARAM,1);self.controls.insert(id,hwnd);
 }
 unsafe fn button(&mut self,parent:HWND,id:u16,label:&str,x:i32,y:i32,w:i32,h:i32){self.child(parent,id,"BUTTON",label,x,y,w,h,BS_OWNERDRAW as u32);}
 unsafe fn edit(&mut self,parent:HWND,id:u16,value:&str,y:i32){self.child(parent,id,"EDIT",value,51,y+19,486,24,ES_AUTOHSCROLL as u32);SendMessageW(self.control(id),EM_SETLIMITTEXT,if id==IMAGE||id==URL{512}else if id==LABEL{32}else{128},0);}
 unsafe fn open_settings(&mut self){
  if !self.settings.is_null(){ShowWindow(self.settings,SW_RESTORE);SetForegroundWindow(self.settings);return;}
  if let Ok(c)=Config::read(&self.base.join("config.json")){self.config=c;}
  self.mode=MODES.iter().position(|&x|x==self.config.mode).unwrap_or(0);self.show_timer=self.config.show_timer;self.opened=Instant::now();self.last_second=0;self.preview_notice="Предпросмотр. Discord отображает кнопки другим пользователям.".into();self.default_preview();
  let app_id=self.config.application_id.clone();if !app_id.is_empty()&&app_id.chars().all(|c|c.is_ascii_digit()){let(tx,rx)=mpsc::channel();self.name_result=Some(rx);thread::spawn(move||{let url=format!("https://discord.com/api/v10/applications/{}/rpc",app_id);if let Ok(bytes)=core::http_get(&url,65536){if let Ok(v)=serde_json::from_slice::<serde_json::Value>(&bytes){if let Some(name)=v["name"].as_str(){let trimmed:String=name.chars().filter(|c|!c.is_control()).take(100).collect();if !trimmed.is_empty(){let _=tx.send(trimmed);}}}}});}
  let instance=GetModuleHandleW(null());let h=GetSystemMetrics(SM_CYSCREEN);let w=GetSystemMetrics(SM_CXSCREEN);self.scale=((h-65) as f32/900.0).min((w-40) as f32/1015.0).min(1.0).max(0.65);
  if !self.font.is_null(){DeleteObject(self.font);DeleteObject(self.small);DeleteObject(self.big);}
  self.font=make_font(self.px(15),400);self.small=make_font(self.px(13),500);self.big=make_font(self.px(30),700);
  let title=wide("RUNSH.PW | Rich Presence");let class=wide("RunshPresenceRustSettings");
  let window=CreateWindowExW(WS_EX_APPWINDOW,class.as_ptr(),title.as_ptr(),WS_POPUP|WS_SYSMENU|WS_MINIMIZEBOX|WS_CLIPCHILDREN,(w-self.px(1015))/2,(h-self.px(900))/2,self.px(1015),self.px(900),null_mut(),null_mut(),instance,self as *mut App as _);
  self.settings=window;
  let region=CreateRoundRectRgn(0,0,self.px(1015)+1,self.px(900)+1,self.px(36),self.px(36));if !region.is_null()&&SetWindowRgn(window,region,1)==0{DeleteObject(region);}
  for i in 0..5{self.button(window,MODE_BASE+i as u16,MODE_LABELS[i],42+86*i as i32,186,80,31);}
  for (id,_,y) in FIELDS{let v=match id{DETAIL=>self.config.custom_details.clone(),STATE=>self.config.custom_state.clone(),PROJECT=>self.config.project.clone(),IMAGE=>self.config.image_key.clone(),HOVER=>self.config.image_text.clone(),LABEL=>self.config.promo_label.clone(),URL=>self.config.promo_url.clone(),_=>String::new()};self.edit(window,id,&v,y);}
  self.button(window,TIMER,"Показывать таймер активности",42,578,470,27);
  self.button(window,REFRESH,"Обновить картинку",602,404,184,39);
  self.button(window,MINIMIZE,"—",903,19,39,31);self.button(window,CLOSE,"×",947,19,39,31);
  self.button(window,CANCEL,"Отмена",719,838,115,41);self.button(window,SAVE,"Сохранить",840,838,148,41);
  SetTimer(window,1,100,None);ShowWindow(window,SW_SHOW);UpdateWindow(window);SetForegroundWindow(window);self.log("settings window opened");
 }
 unsafe fn refresh_image(&mut self){
  let value=self.get(IMAGE);if value.starts_with("https://runsh.pw/presence/"){self.preview=std::fs::read(self.base.join("runsh-pw.gif")).ok().and_then(|b|Preview::get(b).ok());self.preview_notice="Фирменная анимация загружена.".into();return;}
  if !core::valid_https(&value){self.preview_notice="Для ключа Discord картинка появится в самом Discord.".into();return;}
  let(tx,rx)=mpsc::channel();self.preview_result=Some(rx);self.preview_notice="Загрузка изображения…".into();thread::spawn(move||{let r=core::http_get(&value,4*1024*1024).map_err(|e|e.to_string()).and_then(Preview::get);let _=tx.send(r);});
 }
 unsafe fn save_settings(&mut self){
  let c=self.draft();let asset_ok=!c.image_key.is_empty()&&(core::valid_https(&c.image_key)||c.image_key.chars().all(|x|x.is_ascii_alphanumeric()||x=='_'||x=='-'));
  let invalid=if !asset_ok{Some("Укажите HTTPS-ссылку на изображение или ключ ассета.")}else if !c.promo_url.is_empty()&&(!core::valid_https(&c.promo_url)||c.promo_label.trim().is_empty()){Some("Укажите действительную HTTPS-ссылку и название кнопки.")}else if c.mode=="custom"&&c.custom_details.trim().is_empty(){Some("Укажите заголовок своего статуса.")}else{None};
  if let Some(s)=invalid{let s=wide(s);let title=wide("RUNSH.PW");MessageBoxW(self.settings,s.as_ptr(),title.as_ptr(),MB_OK|MB_ICONWARNING);return;}
  match c.save(&self.base.join("config.json")){Ok(())=>{self.config=c;self.restart.store(true,Ordering::Relaxed);self.log("settings saved");DestroyWindow(self.settings);},Err(e)=>{let s=wide(&e.to_string());let t=wide("RUNSH.PW");MessageBoxW(self.settings,s.as_ptr(),t.as_ptr(),MB_OK|MB_ICONERROR);}}
 }
 unsafe fn render(&mut self,dc:HDC){
  fill(dc,self.rect(0,0,1015,900),bg());rounded(dc,self.rect(0,0,1015,900),bg(),border(),self.px(36));rounded(dc,self.rect(27,32,55,55),field(),accent(),self.px(16));txt(dc,self.rect(35,40,44,40),">_",self.big,accent(),DT_LEFT|DT_VCENTER|DT_SINGLELINE);
  txt(dc,self.rect(100,16,600,22),"RUNSH.PW / DESKTOP · RUST",self.small,accent(),DT_SINGLELINE|DT_VCENTER);
  txt(dc,self.rect(99,41,650,38),"Rich Presence Studio",self.big,fg(),DT_SINGLELINE|DT_VCENTER);
  txt(dc,self.rect(101,79,600,17),"Собери собственную активность Discord",self.small,muted(),DT_SINGLELINE|DT_VCENTER);
  fill(dc,self.rect(27,103,961,1),rgb(70,51,48));rounded(dc,self.rect(24,113,542,707),panel(),border(),self.px(24));rounded(dc,self.rect(584,113,407,707),panel(),border(),self.px(24));
  for (s,y) in [("01  АКТИВНОСТЬ",143),("02  ОФОРМЛЕНИЕ",423),("03  КНОПКА",620)]{txt(dc,self.rect(46,y,490,20),s,self.font,accent(),DT_SINGLELINE|DT_VCENTER);}
  txt(dc,self.rect(46,166,490,17),"Режим активности",self.small,muted(),DT_SINGLELINE|DT_VCENTER);
  for(_,name,y)in FIELDS{txt(dc,self.rect(46,y-4,486,18),name,self.small,muted(),DT_SINGLELINE|DT_VCENTER);rounded(dc,self.rect(42,y+8+5,506,34),field(),border(),self.px(14));}
  txt(dc,self.rect(606,133,360,20),"LIVE PREVIEW",self.small,accent(),DT_SINGLELINE|DT_VCENTER);
  txt(dc,self.rect(606,160,368,27),"Как будет выглядеть активность",self.font,fg(),DT_SINGLELINE|DT_VCENTER);
  rounded(dc,self.rect(602,197,371,190),field(),border(),self.px(20));
  txt(dc,self.rect(615,211,345,20),"ИГРАЕТ В",self.small,muted(),DT_SINGLELINE|DT_VCENTER);
  if let Some(p)=&self.preview{if !p.frames.is_empty(){let mut bmi:BITMAPINFO=std::mem::zeroed();bmi.bmiHeader.biSize=std::mem::size_of::<BITMAPINFOHEADER>() as u32;bmi.bmiHeader.biWidth=94;bmi.bmiHeader.biHeight=-94;bmi.bmiHeader.biPlanes=1;bmi.bmiHeader.biBitCount=32;bmi.bmiHeader.biCompression=BI_RGB;StretchDIBits(dc,self.px(615),self.px(234),self.px(94),self.px(94),0,0,94,94,p.frames[p.idx%p.frames.len()].as_ptr() as _,&bmi,DIB_RGB_COLORS,SRCCOPY);}}
  else{fill(dc,self.rect(615,234,94,94),bg());outline(dc,self.rect(615,234,94,94),accent());txt(dc,self.rect(621,252,82,60),"IMG",self.font,accent(),DT_CENTER|DT_VCENTER|DT_SINGLELINE);}
  let c=self.draft();let mode=Mode::from_config(&c).unwrap_or(Mode::Code);let a=core::activity(&c,mode,0,0,None);
  txt(dc,self.rect(725,234,237,23),&self.app_label,self.font,fg(),DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
  txt(dc,self.rect(725,257,237,20),a["details"].as_str().unwrap_or(""),self.small,fg(),DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
  txt(dc,self.rect(725,277,237,20),a["state"].as_str().unwrap_or(""),self.small,muted(),DT_SINGLELINE|DT_VCENTER|DT_END_ELLIPSIS);
  if c.show_timer{let sec=self.opened.elapsed().as_secs();txt(dc,self.rect(725,298,237,20),&format!("◷ {:02}:{:02}",sec/60,sec%60),self.small,rgb(77,202,126),DT_SINGLELINE|DT_VCENTER);}
  if !c.promo_url.is_empty()&&!c.promo_label.is_empty(){rounded(dc,self.rect(615,340,345,34),rgb(53,57,65),rgb(53,57,65),self.px(14));txt(dc,self.rect(615,340,345,34),&c.promo_label,self.font,fg(),DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS);}
  txt(dc,self.rect(606,457,360,46),&self.preview_notice,self.small,muted(),DT_WORDBREAK);
  txt(dc,self.rect(606,509,360,20),"●  LOCAL IPC  /  NO TOKEN",self.small,accent(),DT_SINGLELINE|DT_VCENTER);
  fill(dc,self.rect(602,543,371,1),border());txt(dc,self.rect(606,554,360,20),"АВТОМАТИЧЕСКИЙ РЕЖИМ",self.small,accent(),DT_SINGLELINE|DT_VCENTER);
  txt(dc,self.rect(606,580,358,88),"Auto сохраняет текущие сценарии работы, игры и отдыха. Свой режим показывает выбранную надпись. Настройки не изменяют аватар аккаунта.",self.font,muted(),DT_WORDBREAK);
  rounded(dc,self.rect(602,679,371,88),field(),border(),self.px(18));txt(dc,self.rect(616,691,340,20),"СОВЕТ",self.small,accent(),DT_SINGLELINE);txt(dc,self.rect(616,715,340,48),"Используй «Свой», чтобы настроить текст, картинку и ссылку.",self.small,muted(),DT_WORDBREAK);
 }
}
unsafe fn make_font(height:i32,weight:i32)->HFONT{let face=wide("Segoe UI");CreateFontW(-height,0,0,0,weight,0,0,0,DEFAULT_CHARSET as u32,0,0,CLEARTYPE_QUALITY as u32,0,face.as_ptr())}
unsafe fn fill(dc:HDC,r:RECT,color:u32){let brush=CreateSolidBrush(color);FillRect(dc,&r,brush);DeleteObject(brush);}
unsafe fn rounded(dc:HDC,r:RECT,color:u32,line:u32,diam:i32){let brush=CreateSolidBrush(color);let pen=CreatePen(PS_SOLID,1,line);let ob=SelectObject(dc,brush);let op=SelectObject(dc,pen);RoundRect(dc,r.left,r.top,r.right,r.bottom,diam,diam);SelectObject(dc,op);SelectObject(dc,ob);DeleteObject(pen);DeleteObject(brush);}
unsafe fn outline(dc:HDC,r:RECT,color:u32){let pen=CreatePen(PS_SOLID,1,color);let old_pen=SelectObject(dc,pen);let old_brush=SelectObject(dc,GetStockObject(NULL_BRUSH));Rectangle(dc,r.left,r.top,r.right,r.bottom);SelectObject(dc,old_brush);SelectObject(dc,old_pen);DeleteObject(pen);}
unsafe fn txt(dc:HDC,mut r:RECT,s:&str,font:HFONT,color:u32,flags:u32){let utf=wide(s);let old=SelectObject(dc,font);SetBkMode(dc,TRANSPARENT as i32);SetTextColor(dc,color);DrawTextW(dc,utf.as_ptr(),-1,&mut r,flags);SelectObject(dc,old);}
unsafe fn ptr(hwnd:HWND,msg:u32,lparam:LPARAM)->*mut App{if msg==WM_NCCREATE{let cs=&*(lparam as *const CREATESTRUCTW);SetWindowLongPtrW(hwnd,GWLP_USERDATA,cs.lpCreateParams as isize);}GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut App}
unsafe extern "system" fn settings_proc(hwnd:HWND,msg:u32,wparam:WPARAM,lparam:LPARAM)->LRESULT{
 let p=ptr(hwnd,msg,lparam);if p.is_null(){return DefWindowProcW(hwnd,msg,wparam,lparam);}let a=&mut *p;
 match msg{
 WM_NCCREATE=>DefWindowProcW(hwnd,msg,wparam,lparam),WM_ERASEBKGND=>1,
 WM_NCHITTEST=>{let mut p=POINT{x:(lparam as i16) as i32,y:((lparam>>16)as i16)as i32};ScreenToClient(hwnd,&mut p);if p.y<a.px(103)&&p.x<a.px(890){HTCAPTION as LRESULT}else{HTCLIENT as LRESULT}},
 WM_PAINT=>{let mut ps:PAINTSTRUCT=std::mem::zeroed();let dc=BeginPaint(hwnd,&mut ps);let mut area:RECT=std::mem::zeroed();GetClientRect(hwnd,&mut area);let w=area.right.max(1);let h=area.bottom.max(1);let mem=CreateCompatibleDC(dc);let bmp=CreateCompatibleBitmap(dc,w,h);if !mem.is_null()&&!bmp.is_null(){let old=SelectObject(mem,bmp);a.render(mem);let r=ps.rcPaint;BitBlt(dc,r.left,r.top,r.right-r.left,r.bottom-r.top,mem,r.left,r.top,SRCCOPY);SelectObject(mem,old);DeleteObject(bmp);DeleteDC(mem);}else{a.render(dc);if !bmp.is_null(){DeleteObject(bmp);}if !mem.is_null(){DeleteDC(mem);}}EndPaint(hwnd,&ps);0},
 WM_CTLCOLOREDIT|WM_CTLCOLORSTATIC|WM_CTLCOLORBTN=>{let dc=wparam as HDC;SetTextColor(dc,fg());SetBkColor(dc,field());a.edit_brush as LRESULT},
 WM_DRAWITEM=>{let d=&*(lparam as *const DRAWITEMSTRUCT);let id=d.CtlID as u16;let selected=id>=MODE_BASE&&id<MODE_BASE+5&&(id-MODE_BASE)as usize==a.mode;let primary=selected||id==SAVE;let color=if primary{accent()}else{field()};let backdrop=if id==SAVE||id==CANCEL||id==CLOSE||id==MINIMIZE{bg()}else{panel()};fill(d.hDC,d.rcItem,backdrop);rounded(d.hDC,d.rcItem,color,if primary{accent()}else{border()},a.px(16));let label=if id>=MODE_BASE&&id<MODE_BASE+5{MODE_LABELS[(id-MODE_BASE)as usize]}else{match id{SAVE=>"Сохранить",CANCEL=>"Отмена",REFRESH=>"Обновить картинку",MINIMIZE=>"—",CLOSE=>"×",TIMER=>if a.show_timer{"✓  Показывать таймер активности"}else{"□  Показывать таймер активности"},_=>""}};txt(d.hDC,d.rcItem,label,a.font,fg(),DT_CENTER|DT_VCENTER|DT_SINGLELINE);1},
 WM_COMMAND=>{let id=(wparam&0xFFFF) as u16;let notification=((wparam>>16)&0xFFFF)as u16;if id>=MODE_BASE&&id<MODE_BASE+5&&notification==BN_CLICKED as u16{a.mode=(id-MODE_BASE)as usize;for n in 0..5{InvalidateRect(a.control(MODE_BASE+n),null(),1);}InvalidateRect(hwnd,null(),0);}else if notification==BN_CLICKED as u16{match id{SAVE=>a.save_settings(),CANCEL|CLOSE=>{DestroyWindow(hwnd);},MINIMIZE=>{ShowWindow(hwnd,SW_MINIMIZE);},REFRESH=>a.refresh_image(),TIMER=>{a.show_timer=!a.show_timer;InvalidateRect(a.control(TIMER),null(),1);},_=>{}}}else if notification==EN_CHANGE as u16{InvalidateRect(hwnd,&a.rect(602,197,371,190),0);}0},
 WM_TIMER=>{if let Some(rx)=&a.name_result{match rx.try_recv(){Ok(name)=>{a.app_label=name.clone();let _=std::fs::write(a.base.join("app-name.txt"),name);a.name_result=None;InvalidateRect(hwnd,&a.rect(602,197,371,190),0);},Err(mpsc::TryRecvError::Disconnected)=>{a.name_result=None;},Err(mpsc::TryRecvError::Empty)=>{}}}if let Some(rx)=&a.preview_result{if let Ok(r)=rx.try_recv(){match r{Ok(p)=>{a.preview=Some(p);a.preview_notice="Предпросмотр обновлён.".into();},Err(e)=>a.preview_notice=format!("Ошибка загрузки: {}",e)}a.preview_result=None;InvalidateRect(hwnd,&a.rect(602,450,371,80),0);}}let sec=a.opened.elapsed().as_secs();let mut redraw=sec!=a.last_second;a.last_second=sec;if let Some(p)=a.preview.as_mut(){if p.frames.len()>1{p.idx=(p.idx+1)%p.frames.len();redraw=true;}}if redraw{InvalidateRect(hwnd,&a.rect(602,197,371,190),0);}0},
 WM_CLOSE=>{DestroyWindow(hwnd);0},WM_DESTROY=>{KillTimer(hwnd,1);a.settings=null_mut();a.controls.clear();a.preview=None;a.preview_result=None;a.name_result=None;0},_=>DefWindowProcW(hwnd,msg,wparam,lparam)
 }
}
unsafe extern "system" fn root_proc(hwnd:HWND,msg:u32,wparam:WPARAM,lparam:LPARAM)->LRESULT{
 let p=ptr(hwnd,msg,lparam);if p.is_null(){return DefWindowProcW(hwnd,msg,wparam,lparam);}let a=&mut *p;
 match msg{
 WM_NCCREATE=>DefWindowProcW(hwnd,msg,wparam,lparam),
 TRAY_MSG=>{let ev=lparam as u32;if ev==WM_LBUTTONDBLCLK{a.open_settings();}else if ev==WM_RBUTTONUP{let menu=CreatePopupMenu();let s=wide("Настройки");AppendMenuW(menu,MF_STRING,MENU_SETTINGS as usize,s.as_ptr());let s=wide("Перезапустить");AppendMenuW(menu,MF_STRING,MENU_RESTART as usize,s.as_ptr());AppendMenuW(menu,MF_SEPARATOR,0,null());let s=wide("Выход");AppendMenuW(menu,MF_STRING,MENU_EXIT as usize,s.as_ptr());let mut point:POINT=std::mem::zeroed();GetCursorPos(&mut point);SetForegroundWindow(hwnd);let cmd=TrackPopupMenu(menu,TPM_RETURNCMD|TPM_RIGHTBUTTON,point.x,point.y,0,hwnd,null()) as u16;DestroyMenu(menu);PostMessageW(hwnd,WM_NULL,0,0);match cmd{MENU_SETTINGS=>a.open_settings(),MENU_RESTART=>a.restart.store(true,Ordering::Relaxed),MENU_EXIT=>{DestroyWindow(hwnd);},_=>{}}}0},
 WM_CLOSE=>{DestroyWindow(hwnd);0},WM_DESTROY=>{a.stop.store(true,Ordering::Relaxed);if !a.settings.is_null(){DestroyWindow(a.settings);}let mut nd:NOTIFYICONDATAW=std::mem::zeroed();nd.cbSize=std::mem::size_of::<NOTIFYICONDATAW>()as u32;nd.hWnd=hwnd;nd.uID=TRAY_ID;Shell_NotifyIconW(NIM_DELETE,&nd);PostQuitMessage(0);0},_=>DefWindowProcW(hwnd,msg,wparam,lparam)
 }
}
fn main(){unsafe{
 let args:Vec<String>=std::env::args().collect();let base=std::env::current_exe().ok().and_then(|p|p.parent().map(Path::to_path_buf)).unwrap_or_else(||PathBuf::from("."));
 let config=match Config::read(&base.join("config.json")){Ok(c)=>c,Err(e)=>{let _=std::fs::write(base.join("rust-ui-status.txt"),e.to_string());return;}};
 let m=wide("Local\\RunshPresenceRust.v1");let mutex=CreateMutexW(null(),1,m.as_ptr());if mutex.is_null()||GetLastError()==ERROR_ALREADY_EXISTS{return;}
 let stop=Arc::new(AtomicBool::new(false));let restart=Arc::new(AtomicBool::new(false));let mut a=Box::new(App{base:base.clone(),config,root:null_mut(),settings:null_mut(),controls:HashMap::new(),mode:0,show_timer:true,font:null_mut(),small:null_mut(),big:null_mut(),edit_brush:CreateSolidBrush(field()),icon:null_mut(),scale:1.0,preview:None,preview_result:None,preview_notice:String::new(),app_label:std::fs::read_to_string(base.join("app-name.txt")).ok().filter(|s|!s.trim().is_empty()).unwrap_or_else(||"runsh.pw".into()),name_result:None,opened:Instant::now(),last_second:0,stop:stop.clone(),restart:restart.clone()});
 let instance=GetModuleHandleW(null());let icon_path=wide(&base.join("runsh.ico").to_string_lossy());a.icon=LoadImageW(null_mut(),icon_path.as_ptr(),IMAGE_ICON,32,32,LR_LOADFROMFILE) as HICON;if a.icon.is_null(){a.icon=LoadIconW(null_mut(),IDI_APPLICATION);}
 let rootclass=wide("RunshPresenceRustTray");let settingsclass=wide("RunshPresenceRustSettings");
 for (name,proc)in [(&rootclass,root_proc as unsafe extern "system" fn(HWND,u32,WPARAM,LPARAM)->LRESULT),(&settingsclass,settings_proc as unsafe extern "system" fn(HWND,u32,WPARAM,LPARAM)->LRESULT)]{let mut wc:WNDCLASSW=std::mem::zeroed();wc.lpfnWndProc=Some(proc);wc.hInstance=instance;wc.hCursor=LoadCursorW(null_mut(),IDC_ARROW);wc.hIcon=a.icon;wc.lpszClassName=name.as_ptr();RegisterClassW(&wc);}
 let title=wide("RUNSH.PW");let root=CreateWindowExW(0,rootclass.as_ptr(),title.as_ptr(),0,0,0,0,0,null_mut(),null_mut(),instance,&mut *a as *mut App as _);if root.is_null(){a.log("tray window creation failed");return;}a.root=root;
 let mut nd:NOTIFYICONDATAW=std::mem::zeroed();nd.cbSize=std::mem::size_of::<NOTIFYICONDATAW>()as u32;nd.hWnd=root;nd.uID=TRAY_ID;nd.uFlags=NIF_MESSAGE|NIF_ICON|NIF_TIP;nd.uCallbackMessage=TRAY_MSG;nd.hIcon=a.icon;let tip=wide("RUNSH.PW Rich Presence (Rust)");nd.szTip[..tip.len()].copy_from_slice(&tip);if Shell_NotifyIconW(NIM_ADD,&nd)==0{a.log("tray icon creation failed");return;}a.log("tray running");
 let test=args.iter().any(|s|s=="--ui-test");let mut w=None;if !test{let b=base.clone();let s=stop.clone();let r=restart.clone();w=Some(thread::spawn(move||core::worker(b,s,r)));}if args.iter().any(|s|s=="--settings"||s=="--ui-test"){a.open_settings();}
 let mut msg:MSG=std::mem::zeroed();while GetMessageW(&mut msg,null_mut(),0,0)>0{TranslateMessage(&msg);DispatchMessageW(&msg);}
 stop.store(true,Ordering::Relaxed);if let Some(w)=w{let _=w.join();}if !a.font.is_null(){DeleteObject(a.font);DeleteObject(a.small);DeleteObject(a.big);}DeleteObject(a.edit_brush);ReleaseMutex(mutex);CloseHandle(mutex);
}}
