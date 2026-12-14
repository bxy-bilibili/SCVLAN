/* SCVLAN 极简桌面前端 —— 纯原生 JS + CSS，零框架依赖 */
import './style.css';

// ---------------- 配置 ----------------
const API_BASE = 'http://localhost:2026';
const $ = (s) => document.querySelector(s);

// ---------------- 状态 ----------------
const state = {
  view: 'home',          // home | room
  username: '',
  roomCode: '',
  virtualIP: '',
  subnetBase: '',
  memberTimer: null,
  heartbeatTimer: null,
};

// ---------------- API ----------------
const api = {
  create() {
    return fetch(`${API_BASE}/api/room/create`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ username: state.username }),
    }).then(r => r.json().then(d => r.ok ? d : Promise.reject(d)));
  },
  join(code) {
    return fetch(`${API_BASE}/api/room/join`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ room_code: code, username: state.username }),
    }).then(r => r.json().then(d => r.ok ? d : Promise.reject(d)));
  },
  members(code) {
    return fetch(`${API_BASE}/api/room/${encodeURIComponent(code)}/members`)
      .then(r => r.json().then(d => r.ok ? d : Promise.reject(d)));
  },
  leave() {
    if (!state.roomCode) return;
    return fetch(`${API_BASE}/api/room/leave`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ room_code: state.roomCode, virtual_ip: state.virtualIP }),
    }).catch(() => {});
  },
  heartbeat() {
    if (!state.roomCode) return;
    return fetch(`${API_BASE}/api/room/heartbeat`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ room_code: state.roomCode, virtual_ip: state.virtualIP }),
    }).catch(() => {});
  },
};

// ---------------- Toast ----------------
const toastTimer = { id: null };
function toast(msg, type = '') {
  const el = $('[data-toast]');
  el.textContent = msg;
  el.className = 'toast show ' + type;
  clearTimeout(toastTimer.id);
  toastTimer.id = setTimeout(() => (el.className = 'toast ' + type), 2500);
}

// ---------------- 视图切换 ----------------
function switchView(v) {
  state.view = v;
  document.body.dataset.view = v;
  stopTimers();
}
function stopTimers() {
  clearInterval(state.memberTimer);
  clearInterval(state.heartbeatTimer);
  state.memberTimer = state.heartbeatTimer = null;
}

// ---------------- 进入房间 ----------------
function enterRoom() {
  switchView('room');
  $('[data-room-code]').textContent = state.roomCode;
  $('[data-my-ip]').textContent = state.virtualIP;
  refreshMembers();
  state.memberTimer    = setInterval(refreshMembers, 3000);
  state.heartbeatTimer = setInterval(() => api.heartbeat(), 15000);
}

async function refreshMembers() {
  try {
    const data = await api.members(state.roomCode);
    const list = $('[data-member-list]');
    list.innerHTML = '';
    (data.members || []).forEach(m => {
      const row = document.createElement('div');
      row.className = 'member' + (m.virtual_ip === state.virtualIP ? ' self' : '');
      row.innerHTML = `
        <div class="member-name">
          ${escapeHtml(m.username)}
          ${m.virtual_ip === state.virtualIP ? '<span class="tag">我</span>' : ''}
        </div>
        <div class="member-ip">${escapeHtml(m.virtual_ip)}</div>
      `;
      list.appendChild(row);
    });
    $('[data-member-count]').textContent = (data.members?.length || 0) + ' 台设备在线';
  } catch (e) { /* 网络抖动忽略 */ }
}

// ---------------- 事件绑定 ----------------
document.addEventListener('click', async (e) => {
  if (e.target.id === 'btn-create') {
    const username = $('[data-input-create]').value.trim();
    if (!username) return toast('请输入用户名', 'error');
    state.username = username;
    try {
      const r = await api.create();
      Object.assign(state, r);
      toast(`房间已创建：${r.room_code}`, 'ok');
      enterRoom();
    } catch (d) { toast(d.error || '创建失败', 'error'); }
  }

  if (e.target.id === 'btn-join') {
    const code = $('[data-input-code]').value.trim().toUpperCase();
    const username = $('[data-input-join]').value.trim();
    if (!code) return toast('请输入房间代码', 'error');
    if (!username) return toast('请输入用户名', 'error');
    state.username = username;
    try {
      const r = await api.join(code);
      Object.assign(state, r);
      toast(`已加入 ${r.room_code}`, 'ok');
      enterRoom();
    } catch (d) { toast(d.error || '加入失败', 'error'); }
  }

  if (e.target.id === 'btn-leave') {
    await api.leave();
    state.roomCode = state.virtualIP = state.subnetBase = '';
    switchView('home');
  }

  if (e.target.id === 'btn-copy') {
    try {
      await navigator.clipboard.writeText(state.roomCode);
      toast('房间代码已复制', 'ok');
    } catch {
      const ta = document.createElement('textarea');
      ta.value = state.roomCode; document.body.appendChild(ta);
      ta.select(); document.execCommand('copy'); document.body.removeChild(ta);
      toast('房间代码已复制', 'ok');
    }
  }
});

// 回车提交
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Enter') return;
  if (e.target.dataset.inputCreate) $('#btn-create')?.click();
  if (e.target.dataset.inputJoin)   $('#btn-join')?.click();
});

// 关闭自动退出（Tauri 窗口关闭会触发 pagehide）
window.addEventListener('pagehide', () => {
  if (state.view === 'room') {
    const payload = JSON.stringify({
      room_code: state.roomCode,
      virtual_ip: state.virtualIP,
    });
    fetch(`${API_BASE}/api/room/leave`, {
      method: 'POST', keepalive: true,
      headers: { 'Content-Type': 'application/json' },
      body: payload,
    }).catch(() => {});
  }
});

function escapeHtml(s) {
  return String(s).replace(/[&<>"']/g, c =>
    ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c])
  );
}

// 开发期（dev mode）自动在控制台打印 API 地址
console.log('%c[SCVLAN] 期望 Go 后端运行在 ' + API_BASE, 'color:#7cc8ff');
