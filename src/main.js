import { invoke } from '@tauri-apps/api/core';
import './style.css';

const DEFAULT_BASE = 'http://localhost:2026';
const LS_KEY = 'scvlan_base_url';
const LS_CSS = 'scvlan_custom_css';
// 预设完整主题CSS, 选择后填入自定义样式并应用 qwq
const PRESET_CSS = {
  warm: `:root {
  --bg: #f5efe4;
  --card: #fffdf8;
  --line: #e6dccb;
  --line-strong: #d3c4ad;
  --text: #332a1f;
  --text-soft: #57493a;
  --text-dim: #8a7963;
  --primary: #8a5a2b;
  --primary-hover: #6f4721;
  --danger: #b42318;
  --ok: #3f7a3a;
  --radius: 12px;
}
.topbar {
  background: #fffdf8;
  border-bottom-color: #e6dccb;
}
.card {
  border-color: #e6dccb;
  box-shadow: 0 1px 0 rgba(90, 65, 40, 0.05);
}
.card-head,
.logo,
.thanks-title {
  font-family: Georgia, "Songti SC", "SimSun", serif;
}
.card-head { letter-spacing: 0.4px; }
.row input,
.css-input {
  background: #fffdf8;
  border-color: #d3c4ad;
  border-radius: 9px;
}
.btn { border-radius: 9px; }
.info-grid { background: #e6dccb; }
.img-slot { background: #f5efe4; }`,
  blue: `:root {
  --bg: #edf3f9;
  --card: #ffffff;
  --line: #dbe6f2;
  --line-strong: #b9cde3;
  --text: #14243a;
  --text-soft: #364c68;
  --text-dim: #6b809c;
  --primary: #1f5fa8;
  --primary-hover: #174b87;
  --danger: #b42318;
  --ok: #157347;
  --radius: 12px;
}
.topbar {
  background: #ffffff;
  border-bottom-color: #dbe6f2;
}
.card { border-color: #dbe6f2; }
.brand-icon { background-color: #1f5fa8; }
.row input,
.css-input {
  background: #f8fbff;
  border-color: #b9cde3;
  border-radius: 10px;
}
.row input:focus,
.css-input:focus { border-color: #1f5fa8; }
.info-grid { background: #dbe6f2; }
.info-tile { background: #ffffff; }
.member .avatar {
  background: #edf3f9;
  border-color: #dbe6f2;
  border-radius: 50%;
}
.code-box { color: #1f5fa8; }`,
  green: `:root {
  --bg: #eef4ef;
  --card: #ffffff;
  --line: #d8e6da;
  --line-strong: #b6cdb9;
  --text: #18291d;
  --text-soft: #3a523f;
  --text-dim: #6f8373;
  --primary: #236b3c;
  --primary-hover: #1a5430;
  --danger: #b42318;
  --ok: #157347;
  --radius: 14px;
}
.topbar {
  background: #f8fbf8;
  border-bottom-color: #d8e6da;
}
.card {
  border-color: #d8e6da;
  border-radius: 18px;
  margin-bottom: 16px;
}
.card-head { padding: 14px 18px; }
.card-body { padding: 18px; }
.row input,
.css-input {
  background: #fbfdfb;
  border-color: #b6cdb9;
  border-radius: 12px;
  padding: 11px 13px;
}
.row input:focus,
.css-input:focus { border-color: #236b3c; }
.btn { border-radius: 11px; padding: 10px 15px; }
.info-grid { background: #d8e6da; }
.member .avatar {
  background: #eef4ef;
  border-color: #d8e6da;
  border-radius: 50%;
}
.code-box { color: #236b3c; }`,
  dark: `:root {
  --bg: #111111;
  --card: #1a1a1a;
  --line: #2a2a2a;
  --line-strong: #3d3d3d;
  --text: #f0f0f0;
  --text-soft: #c8c8c8;
  --text-dim: #8a8a8a;
  --primary: #f0f0f0;
  --primary-hover: #ffffff;
  --danger: #f87171;
  --ok: #4ade80;
  --radius: 10px;
}
body,
#app { background: #111111; color: #f0f0f0; }
.topbar {
  background: #1a1a1a;
  border-bottom-color: #2a2a2a;
}
.card {
  background: #1a1a1a;
  border-color: #2a2a2a;
}
.card-head { border-bottom-color: #2a2a2a; }
.btn {
  background: #232323;
  color: #f0f0f0;
  border-color: #3d3d3d;
}
.btn:hover { background: #2c2c2c; border-color: #555555; }
.btn:active { background: #383838; }
.btn-primary {
  background: #f0f0f0;
  border-color: #f0f0f0;
  color: #111111;
}
.btn-primary:hover { background: #ffffff; border-color: #ffffff; }
.btn-text { background: transparent; border-color: transparent; color: #c8c8c8; }
.btn-text:hover { background: #232323; border-color: transparent; }
.btn-danger { color: #f87171; border-color: #4a2626; }
.btn-danger:hover { background: #2a1818; border-color: #6b3030; }
.row input,
.css-input {
  background: #141414;
  color: #f0f0f0;
  border-color: #3d3d3d;
}
.row input:focus,
.css-input:focus { border-color: #f0f0f0; }
.row input::placeholder { color: #666666; }
.info-grid { background: #2a2a2a; }
.info-tile { background: #1a1a1a; }
.member .avatar,
.member .tag,
.img-slot {
  background: #141414;
  border-color: #3d3d3d;
  color: #c8c8c8;
}
.toast { background: #f0f0f0; color: #111111; }
.modal-mask { background: rgba(0, 0, 0, 0.65); }
.modal-card { background: #1a1a1a; border-color: #3d3d3d; }`,
};

const state = {
  view: 'home',
  baseURL: localStorage.getItem(LS_KEY) || DEFAULT_BASE,
  username: '',
  roomCode: '',
  virtualIP: '',
  subnetBase: '',
  _udpPort: 0,
  hasIPv6: false,
  ipv6: '',
  publicIP: '',
  publicPort: 0,
  memberTimer: null,
  heartbeatTimer: null,
  mappingTimer: null,
  linksTimer: null,
  _meshReady: false,
  _kickPending: false,
  prevView: 'home',
  relayMode: '',
  relayUDPPort: 0,
  _relayActive: false,
  _relayAbort: null,
  _relayNotified: false,
  isTauri: !!(window.__TAURI_INTERNALS__ || window.__TAURI__),
};

const $ = (id) => document.getElementById(id);

async function tauriCmd(cmd, args = {}) {
  if (!state.isTauri) return null;
  try { return await invoke(cmd, args); }
  catch (e) { console.warn('[tauri]', cmd, e); return null; }
}

// 失败会抛出的调用, 用来把错误显示到界面 qwq
async function invokeStrict(cmd, args = {}) {
  if (!state.isTauri) throw new Error('当前不在桌面客户端中');
  return await invoke(cmd, args);
}

const api = {
  url(p) { return state.baseURL.replace(/\/$/, '') + p; },
  async post(p, body) {
    const r = await fetch(this.url(p), {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });
    const d = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(d.error || r.statusText);
    return d;
  },
  async get(p) {
    const r = await fetch(this.url(p));
    const d = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(d.error || r.statusText);
    return d;
  },
};

let toastTimer = null;
function toast(msg, type = '') {
  const el = $('toast');
  el.textContent = msg;
  el.className = 'toast show ' + type;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (el.className = 'toast ' + type), 2000);
}

const VIEWS = ['home-view', 'room-view', 'settings-view'];
function showPage(name) {
  state.view = name;
  VIEWS.forEach(v => $(v).style.display = v === name + '-view' ? '' : 'none');
  stopTimers();
  // 顶栏按钮随设置页切换 qwq
  const btn = $('btn-settings');
  if (btn) {
    btn.textContent = name === 'settings' ? '退出' : '设置';
    btn.classList.toggle('active', name === 'settings');
  }
}
function stopTimers() {
  [state.memberTimer, state.heartbeatTimer, state.mappingTimer, state.linksTimer].forEach(clearInterval);
  state.memberTimer = state.heartbeatTimer = state.mappingTimer = state.linksTimer = null;
}

async function createRoom() {
  const u = $('input-create-name').value.trim();
  if (!u) return toast('请输入用户名', 'error');
  state.username = u;
  try {
    const r = await api.post('/api/room/create', { username: u });
    Object.assign(state, {
      roomCode: r.room_code,
      virtualIP: r.virtual_ip,
      subnetBase: r.subnet_base || state.subnetBase,
    });
    toast('房间已创建', 'ok');
    enterRoom();
  } catch (e) { toast(e.message, 'error'); }
}

async function joinRoom() {
  const c = $('input-join-code').value.trim().toUpperCase();
  const u = $('input-join-name').value.trim();
  if (!c) return toast('请输入房间代码', 'error');
  if (!u) return toast('请输入用户名', 'error');
  state.username = u;
  try {
    const r = await api.post('/api/room/join', { room_code: c, username: u });
    Object.assign(state, {
      roomCode: r.room_code,
      virtualIP: r.virtual_ip,
      subnetBase: r.subnet_base || state.subnetBase,
    });
    toast('已加入房间', 'ok');
    enterRoom();
  } catch (e) { toast(e.message, 'error'); }
}

function stopHttpRelay() {
  state._relayActive = false;
  if (state._relayAbort) {
    try { state._relayAbort.abort(); } catch {}
    state._relayAbort = null;
  }
}

async function leaveRoom() {
  stopHttpRelay();
  stopTimers();
  if (state.roomCode) {
    await api.post('/api/room/leave', {
      room_code: state.roomCode,
      virtual_ip: state.virtualIP,
    }).catch(() => {});
  }
  await tauriCmd('tun_stop');
  state.roomCode = state.virtualIP = state.subnetBase = '';
  state._udpPort = 0;
  state.hasIPv6 = false;
  state.ipv6 = '';
  state.publicIP = '';
  state.publicPort = 0;
  state._meshReady = false;
  state.relayMode = '';
  state.relayUDPPort = 0;
  state._relayNotified = false;
  showPage('home');
}

// 虚拟网关固定为房间网段的 .1 qwq
function gatewayIP() {
  if (!state.subnetBase) return '—';
  const b = state.subnetBase.endsWith('.') ? state.subnetBase : state.subnetBase + '.';
  return b + '1';
}

// 服务端 STUN 的 UDP 地址 (跟 HTTP 同端口)
function stunAddr() {
  try {
    const u = new URL(state.baseURL);
    return `${u.hostname}:${u.port || '2026'}`;
  } catch { return 'localhost:2026'; }
}

// 探测本机 IPv6 + 公网映射 qwq
async function netProbe() {
  const p = await tauriCmd('net_probe', { server_addr: stunAddr() });
  if (p) {
    state.hasIPv6 = !!p.has_ipv6;
    state.ipv6 = p.ipv6 || '';
    state.publicIP = p.public_ip || '';
    state.publicPort = p.public_port || 0;
  }
}

function relayUdpAddr() {
  try {
    const u = new URL(state.baseURL);
    return `${u.hostname}:${state.relayUDPPort}`;
  } catch { return ''; }
}

// 启动 TUN 隧道并登记 UDP 端口 qwq
async function startTun() {
  state._meshReady = false;
  state._relayNotified = false;

  // 自动识别平台并准备 TUN 组件 (Windows自动下载 wintun.dll)
  const pi = await tauriCmd('platform_info');
  if (pi) {
    if (pi.tun_kind === 'unsupported') {
      toast('当前平台暂不支持 TUN', 'error');
      return false;
    }
    if (!pi.component_ready) {
      toast(`正在准备 TUN 组件 (${pi.component_name})…`);
      await new Promise(r => setTimeout(r, 80));
      try {
        const res = await invokeStrict('ensure_tun_component');
        toast(res || 'TUN 组件已就绪', 'ok');
        loadPlatformInfo();
      } catch (e) {
        toast(`TUN 组件准备失败: ${e}`, 'error');
        return false;
      }
    }
  }

  let relay = null;
  try {
    const ri = await api.get('/api/relay/info');
    state.relayMode = ri.mode || '';
    state.relayUDPPort = ri.udp_port || 0;
    if (ri.mode === 'http') relay = { mode: 'http' };
    else if (ri.mode === 'udp' && ri.udp_port) relay = { mode: 'udp', udp_port: ri.udp_port, server_addr: relayUdpAddr() };
  } catch { state.relayMode = ''; }
  const cfg = {
    my_virtual_ip: state.virtualIP,
    subnet_base:   state.subnetBase || '10.0.0.',
    udp_listen_port: 0,
    stun_server: stunAddr(),
    room_code: state.roomCode,
    relay,
  };
  try {
    await invokeStrict('tun_start', { tun_cfg: cfg });
    const st = await tauriCmd('tun_status');
    if (st && st.running && st.udp_port) {
      state._udpPort = st.udp_port;
      state.hasIPv6 = !!st.has_ipv6;
      state.ipv6 = st.ipv6 || '';
      state.publicIP = st.public_ip || '';
      state.publicPort = st.public_port || 0;
      toast(`隧道已启动 (UDP ${st.udp_port})`, 'ok');
      await doHeartbeat();      // 立刻登记 UDP 端口/地址信息
      await syncMapping();      // 立刻拉一次对端信息
      return true;
    }
    toast(`TUN 没启动起来: ${st?.tun_name || '请确认管理员/root权限'}`, 'error');
  } catch (e) {
    toast(`TUN 启动失败: ${e}`, 'error');
  }
  return false;
}

async function enterRoom() {
  showPage('room');
  $('copy-code').textContent = state.roomCode;
  $('display-ip').textContent = state.virtualIP;
  $('display-gw').textContent = gatewayIP();
  $('mesh-status').textContent = '等待连接';
  state._udpPort = 0;
  state._meshReady = false;
  state._relayNotified = false;

  refreshMembers();
  state.memberTimer    = setInterval(refreshMembers, 3000);
  state.heartbeatTimer = setInterval(doHeartbeat, 5000);
  state.mappingTimer   = setInterval(syncMapping, 3000);
  state.linksTimer     = setInterval(pollLinks, 1000);

  await netProbe();
  await doHeartbeat();
  await syncMapping();

  if (state.isTauri && state.virtualIP) {
    await startTun();
  } else {
    doHeartbeat();
  }
}

async function doHeartbeat() {
  if (!state.roomCode) return;
  await api.post('/api/room/heartbeat', {
    room_code: state.roomCode,
    virtual_ip: state.virtualIP,
    udp_port: state._udpPort || 0,
    ipv6: state.ipv6 || '',
    has_ipv6: !!state.hasIPv6,
    public_ip: state.publicIP || '',
    public_port: state.publicPort || 0,
  }).catch(() => {});
}

async function syncMapping() {
  if (!state.roomCode) return;
  try {
    const d = await api.get('/api/room/' + encodeURIComponent(state.roomCode) + '/mapping');
    state.subnetBase = d.subnet_base || state.subnetBase;
    if ($('display-gw')) $('display-gw').textContent = gatewayIP();
    const peers = {};
    Object.values(d.mapping || {}).forEach(e => {
      if (e.virtual_ip && e.real_ip) {
        peers[e.virtual_ip] = {
          real_ip: e.real_ip,
          udp_port: e.udp_port || 0,
          ipv6: e.ipv6 || '',
          has_ipv6: !!e.has_ipv6,
          public_ip: e.public_ip || '',
          public_port: e.public_port || 0,
        };
      }
    });
    await tauriCmd('tun_sync', { mapping_json: JSON.stringify(peers) });
  } catch {}
}

function ipNum(ip) {
  return String(ip).split('.').reduce((n, p) => n * 256 + (+p || 0), 0);
}

// 轮询链路状态: 全通提示成功, 打洞失败踢自己 qwq
async function pollLinks() {
  if (!state.roomCode || state._kickPending) return;
  const links = await tauriCmd('tun_links');
  if (!Array.isArray(links)) return;
  const failed = links.find(l => l.state === 'failed');
  if (failed) {
    const peerV6 = !!failed.peer_has_ipv6;
    // 自己没v6且打洞失败 → 自己退出; 双方都有v6还失败 → 虚拟IP大的那侧退出
    const shouldKick = !state.hasIPv6 || (peerV6 && ipNum(state.virtualIP) > ipNum(failed.virtual_ip));
    if (shouldKick) {
      await kickSelf();
      return;
    }
  }
  const el = $('mesh-status');
  const usingRelay = links.some(l => l.state === 'established' && l.mode === 'relay');
  if (usingRelay) startHttpRelay();
  if (links.length > 0 && links.every(l => l.state === 'established')) {
    if (usingRelay) {
      if (el) el.textContent = '正在使用服务端流量转发，请注意流量使用';
      if (!state._relayNotified) {
        state._relayNotified = true;
        state._meshReady = true;
        toast('正在使用服务端流量转发，请注意流量使用', 'ok');
      }
    } else {
      if (el) el.textContent = '稳定连接已建立';
      if (!state._meshReady) {
        state._meshReady = true;
        toast('稳定连接已建立', 'ok');
      }
    }
  } else {
    state._meshReady = false;
    if (el) el.textContent = links.length ? '正在建立稳定连接…' : '等待其他成员加入';
  }
}

// HTTP 长轮询中转: 打洞失败后兜底转发 qwq
function startHttpRelay() {
  if (state._relayActive || state.relayMode !== 'http' || !state.roomCode) return;
  state._relayActive = true;
  const room = state.roomCode, vip = state.virtualIP;
  (async () => {
    while (state._relayActive && state.roomCode === room) {
      let packets = null;
      try { packets = await invokeStrict('tun_relay_drain'); } catch {}
      if (Array.isArray(packets) && packets.length) {
        try {
          await api.post('/api/relay/push', { room_code: room, virtual_ip: vip, packets });
        } catch {
          await new Promise(r => setTimeout(r, 400));
        }
        continue;
      }
      await new Promise(r => setTimeout(r, 25));
    }
  })();
  (async () => {
    while (state._relayActive && state.roomCode === room) {
      const ac = new AbortController();
      state._relayAbort = ac;
      try {
        const u = api.url(`/api/relay/poll?room_code=${encodeURIComponent(room)}&virtual_ip=${encodeURIComponent(vip)}&timeout=15000`);
        const r = await fetch(u, { signal: ac.signal });
        if (!r.ok) throw new Error('relay poll ' + r.status);
        const d = await r.json().catch(() => ({}));
        if (d && Array.isArray(d.packets) && d.packets.length) {
          try { await invokeStrict('tun_relay_inject', { packets: d.packets }); } catch {}
        }
      } catch {
        if (!state._relayActive || state.roomCode !== room) break;
        await new Promise(r => setTimeout(r, 800));
      }
    }
  })();
}

async function kickSelf() {
  if (state._kickPending) return;
  state._kickPending = true;
  try {
    await leaveRoom();
  } finally {
    state._kickPending = false;
  }
  showModal('无法将您加入组网，请检查网络连接后重试。');
}

function showModal(msg) {
  $('modal-text').textContent = msg;
  $('modal-mask').classList.add('show');
}
function hideModal() {
  $('modal-mask').classList.remove('show');
}

async function refreshMembers() {
  try {
    const d = await api.get('/api/room/' + encodeURIComponent(state.roomCode) + '/members');
    const members = d.members || [];
    $('display-count').textContent = members.length;
    const list = $('member-list');
    list.innerHTML = '';
    if (members.length === 0) {
      list.innerHTML = '<div class="empty">暂无成员</div>';
    }
    members.forEach(m => {
      const row = document.createElement('div');
      row.className = 'member' + (m.virtual_ip === state.virtualIP ? ' self' : '');
      const initial = escapeHtml((m.username || '?').trim().slice(0, 1).toUpperCase());
      row.innerHTML = `
        <div class="avatar">${initial}</div>
        <div class="name">${escapeHtml(m.username)}${m.virtual_ip === state.virtualIP ? '<span class="tag">我</span>' : ''}</div>
        <div class="ip">${escapeHtml(m.virtual_ip)}</div>
      `;
      list.appendChild(row);
    });
  } catch {}
}

// 设置页 qwq
function openSettings() {
  $('input-base').value = state.baseURL;
  const cssInput = $('input-custom-css');
  if (cssInput) cssInput.value = localStorage.getItem(LS_CSS) || '';
  syncPresetButtons();
  loadPlatformInfo();
  showPage('settings');
}

// 顶栏设置/退出切换
function toggleSettings() {
  if (state.view === 'settings') {
    const back = state.prevView === 'room' && state.roomCode ? 'room' : 'home';
    showPage(back);
    if (back === 'room') resumeRoomTimers();
    return;
  }
  state.prevView = state.view === 'room' ? 'room' : 'home';
  openSettings();
}

// 从设置页返回房间时恢复轮询 qwq
function resumeRoomTimers() {
  if (!state.roomCode) return;
  state.memberTimer    = setInterval(refreshMembers, 3000);
  state.heartbeatTimer = setInterval(doHeartbeat, 5000);
  state.mappingTimer   = setInterval(syncMapping, 3000);
  state.linksTimer     = setInterval(pollLinks, 1000);
  refreshMembers();
  doHeartbeat();
  syncMapping();
  pollLinks();
}

async function loadPlatformInfo() {
  const el = $('platform-info');
  if (!el) return;
  if (!state.isTauri) {
    el.textContent = 'Browser';
    return;
  }
  const pi = await tauriCmd('platform_info');
  if (!pi) return;
  el.textContent = pi.system || `${pi.os} ${pi.arch}`;
}

function syncPresetButtons() {
  const cur = (localStorage.getItem(LS_CSS) || '').trim();
  let activeName = '';
  document.querySelectorAll('.preset-btn').forEach(b => {
    const css = (PRESET_CSS[b.dataset.preset] || '').trim();
    const match = !!cur && css === cur;
    b.classList.toggle('active', match);
    if (match) activeName = b.textContent;
  });
  const st = $('css-status');
  if (st) {
    if (!cur) st.textContent = '当前：默认样式';
    else if (activeName) st.textContent = `当前：预设「${activeName}」`;
    else st.textContent = '当前：自定义样式';
  }
}

function applyCustomCSS(css) {
  const val = css || '';
  let el = $('custom-css');
  if (!el) {
    el = document.createElement('style');
    el.id = 'custom-css';
    document.head.appendChild(el);
  }
  el.textContent = val;
  localStorage.setItem(LS_CSS, val);
  syncPresetButtons();
}

function loadCustomCSS() {
  const val = localStorage.getItem(LS_CSS) || '';
  const el = document.createElement('style');
  el.id = 'custom-css';
  el.textContent = val;
  document.head.appendChild(el);
  syncPresetButtons();
}

function saveBase() {
  const v = $('input-base').value.trim().replace(/\/$/, '');
  if (!/^https?:\/\/.+/i.test(v)) return toast('地址格式不对', 'error');
  localStorage.setItem(LS_KEY, v);
  state.baseURL = v;
  toast('已保存', 'ok');
}
async function testConnection() {
  const v = $('input-base').value.trim();
  const ok = await (async () => {
    try { return (await fetch(v.replace(/\/$/, '') + '/health')).ok; } catch { return false; }
  })();
  toast(ok ? '连接正常' : '连接失败', ok ? 'ok' : 'error');
}

// 事件绑定 qwq
document.addEventListener('click', async (e) => {
  const t = e.target;
  const id = t.id;

  if (id === 'btn-create')   createRoom();
  if (id === 'btn-join')     joinRoom();
  if (id === 'btn-leave')    leaveRoom();
  if (id === 'btn-settings') toggleSettings();
  if (id === 'btn-modal-ok') hideModal();

  if (id === 'btn-save-base') saveBase();
  if (id === 'btn-test')     testConnection();
  if (id === 'btn-reset') {
    state.baseURL = DEFAULT_BASE;
    $('input-base').value = DEFAULT_BASE;
    localStorage.removeItem(LS_KEY);
    toast('已重置', 'ok');
  }

  if (id === 'btn-import-css') $('input-css-file').click();
  if (id === 'btn-apply-css') {
    applyCustomCSS($('input-custom-css').value);
    toast('已应用样式', 'ok');
  }
  if (id === 'btn-clear-css') {
    $('input-custom-css').value = '';
    applyCustomCSS('');
    toast('已恢复默认样式', 'ok');
  }

  const offLink = t.closest && t.closest('#link-official');
  if (offLink) {
    e.preventDefault();
    if (state.isTauri) tauriCmd('open_external', { url: offLink.href });
    else window.open(offLink.href, '_blank');
  }

  const presetBtn = t.closest && t.closest('.preset-btn');
  if (presetBtn) {
    const css = PRESET_CSS[presetBtn.dataset.preset] || '';
    $('input-custom-css').value = css;
    applyCustomCSS(css);
    toast('已应用预设样式', 'ok');
  }

  if (id === 'btn-copy') {
    navigator.clipboard.writeText(state.roomCode).then(
      () => toast('已复制', 'ok'),
      () => toast('复制失败', 'error')
    );
  }
});

document.addEventListener('change', (e) => {
  if (e.target && e.target.id === 'input-css-file') {
    const file = e.target.files && e.target.files[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      const txt = String(reader.result || '');
      $('input-custom-css').value = txt;
      applyCustomCSS(txt);
      toast('已导入样式', 'ok');
    };
    reader.readAsText(file);
    e.target.value = '';
  }
});

window.addEventListener('pagehide', () => {
  if (state.roomCode) {
    fetch(state.baseURL.replace(/\/$/, '') + '/api/room/leave', {
      method: 'POST', keepalive: true,
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ room_code: state.roomCode, virtual_ip: state.virtualIP }),
    }).catch(() => {});
  }
});

function escapeHtml(s) {
  return String(s).replace(/[&<>"']/g, c =>
    ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c])
  );
}

loadCustomCSS();
showPage('home');
