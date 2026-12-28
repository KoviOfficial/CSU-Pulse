let toastTm = null;
const $ = (id) => document.getElementById(id);

// Tab switching
document.querySelectorAll('.tab-btn').forEach((btn) => {
  btn.addEventListener('click', () => {
    document.querySelectorAll('.tab-btn').forEach((b) => b.classList.remove('active'));
    document.querySelectorAll('.panel').forEach((p) => p.classList.remove('active'));
    btn.classList.add('active');
    $('tab-' + btn.dataset.tab).classList.add('active');
    if (btn.dataset.tab === 'logs') refresh(false);
  });
});

function toast(msg, ok = true) {
  const el = $('toast');
  el.textContent = msg;
  el.className = 'toast ' + (ok ? 'ok' : 'err');
  el.style.display = 'block';
  clearTimeout(toastTm);
  toastTm = setTimeout(() => { el.style.display = 'none'; }, 3200);
}

async function call(op,input={}) {
  try {return await window.__TAURI__.core.invoke('execute',{op,input});}
  catch(e) {return {ok:false,error:String(e),message:String(e)};}
}

function pad2(n) { return String(n).padStart(2, '0'); }

function readProfile() {
  const p = $('preset').value;
  return {
    username: $('username').value.trim(),
    lon: parseFloat($('lon').value) || 0,
    lat: parseFloat($('lat').value) || 0,
    place_name: p ? p.split(',')[2] : '自定义坐标',
    scatter_radius_m: parseFloat($('scatter').value) || 0,
    hour: parseInt($('hour').value, 10) || 0,
    minute: parseInt($('minute').value, 10) || 0,
    until_date: $('untilDate').value.trim(),
    desktop_alert: $('desktopAlert').checked,
    alert_on_success: $('alertOnSuccess').checked,
    webhook_url: $('whUrl').value.trim(),
    webhook_driver: $('whDriver').value
  };
}

function matchPreset(lon, lat, name) {
  for (const opt of $('preset').options) {
    if (!opt.value) continue;
    const [pLon, pLat, pName] = opt.value.split(',');
    if (Math.abs(parseFloat(pLon) - lon) < 0.0005 && Math.abs(parseFloat(pLat) - lat) < 0.0005) return opt.value;
    if (name && pName && name.includes(pName)) return opt.value;
  }
  return '';
}

function render(data, fill = false) {
  const p = data.profile || {};
  const j = data.journal || {};
  const s = data.schedule || {};
  const done = j.completed_day && j.completed_day === data.today;
  const tStr = `${pad2(p.hour ?? 20)}:${pad2(p.minute ?? 0)}`;

  const synced=s.status==='ready';
  $('whUrl').placeholder=data.has_webhook?'已加密保存（留空不变）':'留空不启用';
  $('btnArm').disabled=s.status==='unknown';
  $('btnArm').dataset.unknown=String(s.status==='unknown');
  $('btnArm').textContent=s.pending||s.status==='mismatch'?'重新同步':'开启定时';
  $('statusDot').className = 'status-dot' + (synced ? ' live' : '');
  $('btnArm').style.display = synced ? 'none' : '';
  $('btnDisarm').style.display = s.armed ? '' : 'none';

  const parts = [
    synced ? '已启用 · '+tStr : ({unknown:'计划查询失败',disabled:'任务已禁用',mismatch:'计划待同步'})[s.status] || (s.pending?'计划待同步':'未开启'),
    p.until_date ? `至 ${p.until_date}` : '',
    data.isolated ? '隔离预览' : data.expired ? '已到期' : done ? '今日已完成' : j.paused_day === data.today ? '今日暂停' : '今日待执行'
  ].filter(Boolean);
  $('headerMeta').textContent = parts.join(' · ');

  const at = $('authTag');
  if (data.has_password) {
    at.className = 'tag ok'; at.textContent = '已加密保存';
  } else if (data.has_token || data.has_cookie) {
    at.className = 'tag'; at.textContent = '仅会话有效';
  } else {
    at.className = 'tag'; at.textContent = '未配置';
  }
  $('btnClearVault').style.display = (data.has_password || data.has_token || data.has_cookie) ? '' : 'none';
  $('password').placeholder = data.has_password ? '已加密保存（留空不变）' : '本机钥匙串加密保存';

  const logs = data.logs || [];
  $('logView').textContent = logs.length ? logs.join('\n') : '暂无日志';
  $('logView').scrollTop = $('logView').scrollHeight;

  if (fill) {
    $('username').value = p.username || '';
    $('lon').value = p.lon ?? 112.9362;
    $('lat').value = p.lat ?? 28.1615;
    $('scatter').value = p.scatter_radius_m ?? 15;
    $('hour').value = p.hour ?? 20;
    $('minute').value = p.minute ?? 0;
    $('untilDate').value = p.until_date || '';
    $('desktopAlert').checked = !!p.desktop_alert;
    $('alertOnSuccess').checked = !!p.alert_on_success;
    $('whUrl').value = '';
    $('whDriver').value = p.webhook_driver || 'auto';
    $('preset').value = matchPreset(p.lon ?? 112.9362, p.lat ?? 28.1615, p.place_name || '');
  }
}

async function refresh(fill = false) {
  try {
    const d = await call('snapshot');
    if (d.ok) {render(d, fill); return d;} else toast(d.error,false);
  } catch {
    toast('服务已断开，请重新打开应用', false);
  }
}

async function saveAll(arming=false) {
  const res = await call('profile', {
    profile: readProfile(), arming:arming===true,
    password: $('password').value,clear_webhook:$('clearWebhook').checked
  });
  if (res.ok) {
    $('password').value = ''; $('whUrl').value=''; $('clearWebhook').checked=false;
    toast(res.message || '已保存', true);
    await refresh(false);
    return true;
  }
  toast(res.error || '保存失败', false);await refresh(false);
  return false;
}

$('preset').addEventListener('change', (e) => {
  if (!e.target.value) return;
  const [lon, lat] = e.target.value.split(',');
  $('lon').value = lon;
  $('lat').value = lat;
});

$('btnSave').addEventListener('click', saveAll);
$('btnSaveAlerts').addEventListener('click', saveAll);
$('btnReload').addEventListener('click', () => refresh(false));

$('btnVerify').addEventListener('click', async (e) => {
  e.target.disabled = true;
  e.target.textContent = '验证中...';
  try {
    if (!$('username').value.trim()) return toast('请填写学号',false);
    if (!(await saveAll())) return;
    const res = await call('verify');
    toast(res.ok ? res.message : (res.error || '验证失败'), !!res.ok);
    await refresh(false);
  } finally {
    e.target.disabled = false;
    e.target.textContent = '验证登录';
  }
});

$('btnPunch').addEventListener('click', async (e) => {
  e.target.disabled = true;
  e.target.textContent = '打卡中...';
  try {
    if (!(await saveAll())) return;
    const res = await call('punch');
    toast(res.message || (res.ok ? '打卡成功' : '打卡失败'), !!res.ok);
    await refresh(false);
  } finally {
    e.target.disabled = false;
    e.target.textContent = '立即打卡';
  }
});

$('btnArm').addEventListener('click', async (e) => {
  e.target.disabled = true;
  try {
    if (!(await saveAll(true))) return;
    const res = await call('schedule/arm');
    toast(res.ok ? '已开启后台自动打卡' : (res.error || '开启失败'), !!res.ok);
    await refresh(false);
  } finally { e.target.disabled = e.target.dataset.unknown==='true'; }
});

$('btnDisarm').addEventListener('click', async (e) => {
  e.target.disabled = true;
  try {
    const res = await call('schedule/disarm');
    toast(res.ok ? '已停用定时任务' : (res.error || '停用失败'), !!res.ok);
    await refresh(false);
  } finally { e.target.disabled = false; }
});

$('btnClearVault').addEventListener('click', async () => {
  if (!confirm('确认清空本机账号密码与会话？已保存的通知地址会保留。')) return;
  const res = await call('vault/clear');
  toast(res.ok ? res.message : res.error, !!res.ok);
  await refresh(false);
});

$('btnTestAlerts').addEventListener('click', async () => {
  const res = await call('alerts/test', {desktop_alert:$('desktopAlert').checked,webhook_url:$('whUrl').value.trim(),webhook_driver:$('whDriver').value,clear_webhook:$('clearWebhook').checked});
  toast(res.ok ? '测试通知已发送' : res.error, !!res.ok);
});

$('btnExit').addEventListener('click',()=>window.__TAURI__.core.invoke('close_window'));
refresh(true);
