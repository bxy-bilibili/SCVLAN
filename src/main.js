import { invoke } from '@tauri-apps/api/core';
import './style.css';

const DEFAULT_BASE = 'http://localhost:2026';
const LS_KEY = 'scvlan_base_url';
const LS_PORTS = 'scvlan_ports';
const LS_MODE = 'scvlan_mode';

const state = {
  view: 'home',
  baseURL: localStorage.getItem(LS_KEY) || DEFAULT_BASE,
  username: '',
  roomCode: '',
  virtualIP: '',
  subnetBase: '',
  ports: JSON.parse(localStorage.getItem(LS_PORTS) || '[]'),
  mode: localStorage.getItem(LS_MODE) || 'tun',
  _udpPort: 0,
  memberTimer: null,
  heartbeatTimer: null,
  mappingTimer: null,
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
}
function stopTimers() {
  [state.memberTimer, state.heartbeatTimer, state.mappingTimer].forEach(clearInterval);
  state.memberTimer = state.heartbeatTimer = state.mappingTimer = null;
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

async function leaveRoom() {
  stopTimers();
  if (state.roomCode) {
    await api.post('/api/room/leave', {
      room_code: state.roomCode,
      virtual_ip: state.virtualIP,
    }).catch(() => {});
  }
  await tauriCmd('proxy_stop_all');
  await tauriCmd('mode_set', { mode: state.mode }); // 停掉 TUN
  state.roomCode = state.virtualIP = state.subnetBase = '';
  state._udpPort = 0;
  showPage('home');
}

// 启动 TUN 全局代理并登记 UDP 端口 qwq
async function startTun() {
  const cfg = {
    my_virtual_ip: state.virtualIP,
    subnet_base:   state.subnetBase || '10.0.0.',
    udp_listen_port: 0,
  };
  try {
    await invokeStrict('mode_set', { mode: 'tun', tun_cfg: cfg });
    const st = await tauriCmd('mode_get');
    if (st && st.running && st.udp_port) {
      state._udpPort = st.udp_port;
      toast(`全局代理已启动 (UDP ${st.udp_port})`, 'ok');
      await doHeartbeat();      // 立刻登记 UDP 端口
      await syncMapping();      // 立刻拉一次对端信息
      return true;
    }
    toast('TUN 没启动起来, 请确认管理员权限 + wintun.dll 在 exe 同目录', 'error');
  } catch (e) {
    toast(`TUN 启动失败: ${e}`, 'error');
  }
  return false;
}

async function enterRoom() {
  showPage('room');
  $('copy-code').textContent = state.roomCode;
  $('display-ip').textContent = state.virtualIP;
  updateTopbar();
  state._udpPort = 0;

  refreshMembers();
  state.memberTimer    = setInterval(refreshMembers, 3000);
  state.heartbeatTimer = setInterval(doHeartbeat, 5000);
  state.mappingTimer   = setInterval(syncMapping, 3000);
  doHeartbeat();
  syncMapping();

  if (state.isTauri && state.virtualIP && state.mode === 'tun') {
    await startTun();
  }
}

async function doHeartbeat() {
  if (!state.roomCode) return;
  await api.post('/api/room/heartbeat', {
    room_code: state.roomCode,
    virtual_ip: state.virtualIP,
    udp_port: state._udpPort || 0,
  }).catch(() => {});
}

async function syncMapping() {
  if (!state.roomCode) return;
  try {
    const d = await api.get('/api/room/' + encodeURIComponent(state.roomCode) + '/mapping');
    state.subnetBase = d.subnet_base || state.subnetBase;
    const flat = {};
    const peers = {};
    Object.values(d.mapping || {}).forEach(e => {
      if (e.virtual_ip && e.real_ip) {
        flat[e.virtual_ip] = e.real_ip;
        peers[e.virtual_ip] = { real_ip: e.real_ip, udp_port: e.udp_port || 0 };
      }
    });
    await tauriCmd('proxy_sync', { mapping_json: JSON.stringify(flat) });
    await tauriCmd('tun_sync', { mapping_json: JSON.stringify(peers) });
  } catch {}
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
      row.innerHTML = `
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
  document.querySelector(`input[name="mode"][value="${state.mode}"]`).checked = true;
  renderModeUI();
  renderPortTable();
  refreshListenerCount();
  showPage('settings');
}

function renderModeUI() {
  // 端口监听卡片只在 port_forward 模式显示
  $('port-card').style.display = state.mode === 'port_forward' ? '' : 'none';
  $('tun-card').style.display   = state.mode === 'tun' ? '' : 'none';
}

async function refreshListenerCount() {
  if (state.mode === 'port_forward') {
    const list = await tauriCmd('proxy_list') || [];
    $('tun-status').textContent = list.length ? `监听 ${list.length} 个端口` : '未启动';
    $('tun-udp').textContent = '—';
  } else {
    const st = await tauriCmd('mode_get');
    $('tun-status').textContent = st?.running ? '运行中' : '未启动';
    $('tun-udp').textContent = st?.udp_port || '—';
  }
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

// 端口表格 qwq
function renderPortTable() {
  const list = $('port-list');
  list.innerHTML = '';
  if (state.ports.length === 0) {
    list.innerHTML = '<div class="port-empty">还没配置端口, 点下方 "+ 添加端口"</div>';
    return;
  }
  state.ports.forEach((p, i) => {
    const row = document.createElement('div');
    row.className = 'port-row';
    row.innerHTML = `
      <div class="p-cell p-port"><input type="number" value="${p.local_port}" min="1" max="65535" data-field="local_port" data-idx="${i}" /></div>
      <div class="p-cell p-vip"><input value="${escapeHtml(p.virtual_ip)}" data-field="virtual_ip" data-idx="${i}" /></div>
      <div class="p-cell p-rport"><input type="number" value="${p.remote_port}" min="1" max="65535" data-field="remote_port" data-idx="${i}" /></div>
      <div class="p-cell p-del"><button class="btn btn-danger btn-sm" data-del="${i}">×</button></div>
    `;
    list.appendChild(row);
  });
}

function collectPorts() {
  const result = [...state.ports];
  document.querySelectorAll('#port-list input').forEach(inp => {
    const idx = +inp.dataset.idx;
    const field = inp.dataset.field;
    result[idx] = result[idx] || {};
    if (field === 'local_port' || field === 'remote_port') result[idx][field] = +inp.value || 0;
    else result[idx][field] = inp.value.trim();
  });
  return result.filter(p => p.local_port && p.virtual_ip && p.remote_port);
}

async function saveAndStartPorts() {
  state.ports = collectPorts();
  localStorage.setItem(LS_PORTS, JSON.stringify(state.ports));
  await tauriCmd('proxy_stop_all');
  for (const p of state.ports) {
    await tauriCmd('proxy_start', {
      local_port: p.local_port,
      remote_port: p.remote_port,
      virtual_ip: p.virtual_ip,
    });
  }
  toast(`已启动 ${state.ports.length} 个隧道`, 'ok');
  refreshListenerCount();
}
async function stopAllPorts() {
  await tauriCmd('proxy_stop_all');
  toast('已全部停止', 'ok');
  refreshListenerCount();
}

function updateTopbar() {
  $('current-mode').textContent = state.mode === 'tun' ? '全局代理' : '端口监听';
}

// 事件绑定 qwq
document.addEventListener('click', async (e) => {
  const t = e.target;
  const id = t.id;

  if (id === 'btn-create')   createRoom();
  if (id === 'btn-join')     joinRoom();
  if (id === 'btn-leave')    leaveRoom();
  if (id === 'btn-settings') openSettings();
  if (id === 'btn-back')     showPage('home');

  if (id === 'btn-save-base') saveBase();
  if (id === 'btn-test')     testConnection();
  if (id === 'btn-reset') {
    state.baseURL = DEFAULT_BASE;
    $('input-base').value = DEFAULT_BASE;
    localStorage.removeItem(LS_KEY);
    toast('已重置', 'ok');
  }

  if (id === 'btn-add-port') {
    state.ports.push({ local_port: 25565, remote_port: 25565, virtual_ip: '10.1.1.3' });
    renderPortTable();
  }
  if (id === 'btn-save-ports') saveAndStartPorts();
  if (id === 'btn-stop-all')   stopAllPorts();

  const delIdx = t.dataset.del;
  if (delIdx !== undefined) { state.ports.splice(+delIdx, 1); renderPortTable(); }

  if (id === 'btn-copy') {
    navigator.clipboard.writeText(state.roomCode).then(
      () => toast('已复制', 'ok'),
      () => toast('复制失败', 'error')
    );
  }
});

// 模式切换 (radio change)
document.addEventListener('change', async (e) => {
  if (e.target.matches('input[name="mode"]')) {
    const newMode = e.target.value;
    state.mode = newMode;
    localStorage.setItem(LS_MODE, newMode);
    renderModeUI();
    updateTopbar();
    toast(`已切换模式: ${newMode === 'tun' ? '全局代理' : '端口监听'}`, 'ok');

    // 如果已经在房间, 立即应用
    if (state.roomCode && state.isTauri) {
      if (newMode === 'tun') {
        await startTun();
      } else {
        await tauriCmd('mode_set', { mode: 'port_forward' });
        state._udpPort = 0;
        doHeartbeat();
      }
      refreshListenerCount();
    }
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

updateTopbar();
showPage('home');
