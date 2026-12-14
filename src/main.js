//SCVLAN桌面前端qwq
import './style.css';

//接口地址qwq
const API_BASE = 'http://localhost:2026';
const $ = (s) => document.querySelector(s);

//全局状态qwq
const state = {
  view: 'home',
  username: '',
  roomCode: '',
  virtualIP: '',
  subnetBase: '',
  memberTimer: null,
  heartbeatTimer: null,
};

//API调用qwq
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

//Toast提示qwq
let toastId = null;
function toast(msg, type = '') {
  const el = $('[data-toast]');
  el.textContent = msg;
  el.className = 'toast show ' + type;
  clearTimeout(toastId);
  toastId = setTimeout(() => (el.className = 'toast ' + type), 2500);
}

//视图切换qwq
function switchView(v) {
  state.view = v;
  document.body.dataset.view = v;
  stopTimers();
}

//停定时器qwq
function stopTimers() {
  clearInterval(state.memberTimer);
  clearInterval(state.heartbeatTimer);
  state.memberTimer = state.heartbeatTimer = null;
}

//进入房间qwq
function enterRoom() {
  switchView('room');
  $('[data-room-code]').textContent = state.roomCode;
  $('[data-my-ip]').textContent = state.virtualIP;
  refreshMembers();
  state.memberTimer    = setInterval(refreshMembers, 3000);
  state.heartbeatTimer = setInterval(() => api.heartbeat(), 15000);
}

//刷新成员qwq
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
  } catch {}
}

//点击事件qwq
document.addEventListener('click', async (e) => {
  if (e.target.id === 'btn-create') {
    const username = $('[data-input-create]').value.trim();
    if (!username) return toast('请输入用户名', 'error');
    state.username = username;
    try {
      const r = await api.create();
      Object.assign(state, r);
      toast(`房间已创建: ${r.room_code}`, 'ok');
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

//回车提交qwq
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Enter') return;
  if (e.target.dataset.inputCreate) document.getElementById('btn-create')?.click();
  if (e.target.dataset.inputJoin)   document.getElementById('btn-join')?.click();
});

//关闭自动退出qwq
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

//HTML转义qwq
function escapeHtml(s) {
  return String(s).replace(/[&<>"']/g, c =>
    ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c])
  );
}
