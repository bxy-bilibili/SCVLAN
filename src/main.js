import './style.css';

const DEFAULT_BASE = 'http://localhost:2026';
const LS_KEY = 'scvlan_base_url';

const state = {
  view: 'home',
  baseURL: localStorage.getItem(LS_KEY) || DEFAULT_BASE,
  username: '',
  roomCode: '',
  virtualIP: '',
  memberTimer: null,
  heartbeatTimer: null,
};

const $ = (id) => document.getElementById(id);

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
  async health() {
    try { await fetch(this.url('/health')); return true; }
    catch { return false; }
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
  clearInterval(state.memberTimer);
  clearInterval(state.heartbeatTimer);
  state.memberTimer = state.heartbeatTimer = null;
}

async function createRoom() {
  const u = $('input-create-name').value.trim();
  if (!u) return toast('请输入用户名', 'error');
  state.username = u;
  try {
    const r = await api.post('/api/room/create', { username: u });
    Object.assign(state, { roomCode: r.room_code, virtualIP: r.virtual_ip });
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
    Object.assign(state, { roomCode: r.room_code, virtualIP: r.virtual_ip });
    toast('已加入房间', 'ok');
    enterRoom();
  } catch (e) { toast(e.message, 'error'); }
}

async function leaveRoom() {
  if (state.roomCode) {
    await api.post('/api/room/leave', {
      room_code: state.roomCode,
      virtual_ip: state.virtualIP,
    }).catch(() => {});
  }
  state.roomCode = state.virtualIP = '';
  showPage('home');
}

function enterRoom() {
  showPage('room');
  $('copy-code').textContent = state.roomCode;
  $('display-ip').textContent = state.virtualIP;
  refreshMembers();
  state.memberTimer    = setInterval(refreshMembers, 3000);
  state.heartbeatTimer = setInterval(doHeartbeat, 15000);
}

async function doHeartbeat() {
  if (!state.roomCode) return;
  api.post('/api/room/heartbeat', {
    room_code: state.roomCode,
    virtual_ip: state.virtualIP,
  }).catch(() => {});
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

function openSettings() {
  $('input-base').value = state.baseURL;
  showPage('settings');
}
function saveSettings() {
  const v = $('input-base').value.trim().replace(/\/$/, '');
  if (!/^https?:\/\/.+/i.test(v)) return toast('地址格式不对', 'error');
  localStorage.setItem(LS_KEY, v);
  state.baseURL = v;
  toast('已保存', 'ok');
  showPage('home');
}
async function testConnection() {
  const v = $('input-base').value.trim();
  const ok = await (async () => {
    try {
      const r = await fetch(v.replace(/\/$/, '') + '/health');
      return r.ok;
    } catch { return false; }
  })();
  toast(ok ? '连接正常' : '连接失败', ok ? 'ok' : 'error');
}

document.addEventListener('click', (e) => {
  const id = e.target.id;
  if (id === 'btn-create')   createRoom();
  if (id === 'btn-join')     joinRoom();
  if (id === 'btn-leave')    leaveRoom();
  if (id === 'btn-settings') openSettings();
  if (id === 'btn-back')     showPage('home');
  if (id === 'btn-save')     saveSettings();
  if (id === 'btn-test')     testConnection();
  if (id === 'btn-reset') {
    state.baseURL = DEFAULT_BASE;
    $('input-base').value = DEFAULT_BASE;
    localStorage.removeItem(LS_KEY);
    toast('已重置', 'ok');
  }
  if (id === 'btn-copy') {
    navigator.clipboard.writeText(state.roomCode).then(
      () => toast('已复制', 'ok'),
      () => toast('复制失败', 'error')
    );
  }
});

window.addEventListener('pagehide', () => {
  if (state.view === 'room' && state.roomCode) {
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

showPage('home');
