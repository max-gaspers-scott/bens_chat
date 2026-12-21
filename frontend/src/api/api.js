const resolveApiBaseUrl = () => {
  if (process.env.REACT_APP_API_URL) {
    return process.env.REACT_APP_API_URL;
  }

  if (typeof window !== 'undefined') {
    const isLocalCraDevServer =
      (window.location.hostname === 'localhost' || window.location.hostname === '127.0.0.1') &&
      window.location.port === '3000';

    if (isLocalCraDevServer) {
      return 'http://localhost:9821';
    }
  }

  return '';
};

const API_BASE_URL = resolveApiBaseUrl();

const TOKEN_STORAGE_KEY = 'authToken';

const jsonHeaders = () => ({ 'Content-Type': 'application/json' });

const authHeaders = () => {
  const token = localStorage.getItem(TOKEN_STORAGE_KEY);
  const headers = token
    ? { ...jsonHeaders(), Authorization: `Bearer ${token}` }
    : jsonHeaders();

  return headers;
};

// For requests with a raw body (like image uploads), let the browser set
// Content-Type itself rather than claiming the payload is JSON.
const authOnlyHeaders = () => {
  const token = localStorage.getItem(TOKEN_STORAGE_KEY);
  return token ? { Authorization: `Bearer ${token}` } : {};
};

let unauthorizedHandler = null;

const apiFetch = async (url, options = {}) => {
  const response = await fetch(url, options);
  if (response.status === 401) {
    localStorage.removeItem(TOKEN_STORAGE_KEY);
    if (unauthorizedHandler) {
      unauthorizedHandler();
    }
    throw new Error('Unauthorized');
  }
  return response;
};

export const getSocketUrl = () => {
  if (process.env.REACT_APP_SOCKET_URL) {
    return process.env.REACT_APP_SOCKET_URL;
  }

  if (API_BASE_URL) {
    return API_BASE_URL;
  }

  if (typeof window !== 'undefined') {
    return window.location.origin;
  }

  return '';
};

export const api = {
  registerUnauthorizedHandler(handler) {
    unauthorizedHandler = handler;
  },

  setToken(token) {
    localStorage.setItem(TOKEN_STORAGE_KEY, token);
  },

  getToken() {
    return localStorage.getItem(TOKEN_STORAGE_KEY);
  },

  clearToken() {
    localStorage.removeItem(TOKEN_STORAGE_KEY);
  },

  // Health check
  async health() {
    const response = await apiFetch(`${API_BASE_URL}/health`);
    return response.text();
  },

  // Sign up - create a new user.
  // The backend `users` table keys on `name`, and the create-user handler hashes
  // whatever it receives in the `password_hash` field, so the plaintext password
  // is sent there.
  async signUp({ username, email, password, phone_number }) {
    const response = await apiFetch(`${API_BASE_URL}/users`, {
      method: 'POST',
      headers: jsonHeaders(),
      body: JSON.stringify({
        name: username,
        phone_number: phone_number || null,
        email,
        password_hash: password,
      }),
    });
    return response.json();
  },

  // Login - verify username/password and return a JWT
  async login(username, password) {
    const response = await apiFetch(`${API_BASE_URL}/auth/login`, {
      method: 'POST',
      headers: jsonHeaders(),
      body: JSON.stringify({ username, password }),
    });
    return response.json();
  },

  // Create a new chat by posting a root message (parent = null). The backend
  // also registers the sender as a participant of the new chat.
  async createChat({ sender_name, title }) {
    const response = await apiFetch(`${API_BASE_URL}/messages`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({
        sender_name,
        parent: null,
        content: { title: title },
      }),
    });
    return response.json();
  },

  // Link a user to a chat (add a participant). chat_id is the chat's root message id.
  async linkUserToChat(user_name, chat_id) {
    const response = await apiFetch(`${API_BASE_URL}/user-chats`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({
        chat_participant_id: crypto.randomUUID(),
        chat_id,
        user_name,
      }),
    });
    const result = await response.json();
    if (result.res === 'success') return result;

    // Turn the backend's status / database error into a readable message.
    const detail = String(result.res || '');
    let error;
    if (response.status === 403) {
      error = `You can't add people to a chat you're not in.`;
    } else if (detail.includes('duplicate key')) {
      error = `"${user_name}" is already in this chat.`;
    } else if (detail.includes('foreign key')) {
      error = `User "${user_name}" not found.`;
    } else {
      error = `Couldn't add "${user_name}" to the chat.`;
    }
    return { ...result, error };
  },

  // Get the chats (root messages) a user participates in
  async getUserChats(username) {
    const response = await apiFetch(
      `${API_BASE_URL}/user-chats?username=${encodeURIComponent(username)}`,
      { headers: authHeaders() }
    );
    return response.json();
  },

  // Get a message and its whole subtree (flat, ordered by sent_at). parent may be
  // any message id; it becomes the top of the view.
  async getMessages(parent) {
    const response = await apiFetch(
      `${API_BASE_URL}/messages?parent=${encodeURIComponent(parent)}`,
      { headers: authHeaders() }
    );
    return response.json();
  },

  // Send a message. content is the message body object ({ text, url? }) stored as JSONB.
  async sendMessage({ sender_name, parent, content }) {
    const response = await apiFetch(`${API_BASE_URL}/messages`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({ sender_name, parent_id: parent, content }),
    });
    return response.json();
  },

  // Create a new Connect4 game as a message in a chat.
  // senderName   – the logged-in user (becomes player1 / Red)
  // chatId       – parent message id (the chat root)
  // boardName    – arbitrary display name for the game
  // opponent     – username of the other player (player2 / Yellow)
  async createConnect4({ senderName, chatId, boardName, opponent }) {
    const grid = Array.from({ length: 7 }, () => ({ row: [] }));
    const content = {
      turn: 'Red',
      player1: senderName,
      player2: opponent,
      name: boardName,
      grid,
      winner: "GameStillGoing",
    };
    const response = await apiFetch(`${API_BASE_URL}/messages`, {
      method: 'POST',
      headers: authHeaders(),
      body: JSON.stringify({ sender_name: senderName, parent_id: chatId, content }),
    });
    return response.json();
  },

  // Drop a piece into a Connect4 game. name is the game's name field, colIndex is 0-based.
  async updateConnect4(name, colIndex) {
    const response = await apiFetch(
      `${API_BASE_URL}/messages?name=${encodeURIComponent(name)}`,
      {
        method: 'PATCH',
        headers: authHeaders(),
        body: JSON.stringify({ content: colIndex }),
      }
    );
    return response.json();
  },

  // Upload an image through the backend. Sending the bytes to our own API keeps
  // uploads working even when object storage is not reachable from the browser.
  async uploadImage(chatId, file) {
    const fileName = file.name || '';
    const fileExtension = fileName.includes('.') ? fileName.split('.').pop() : '';
    const response = await apiFetch(
      `${API_BASE_URL}/minio-upload?chat_id=${encodeURIComponent(chatId)}&file_extension=${encodeURIComponent(fileExtension)}`,
      {
        method: 'POST',
        headers: authOnlyHeaders(),
        body: file,
      }
    );
    let result = {};
    try {
      result = await response.json();
    } catch {
      // Non-JSON failures (for example an oversized-body rejection) are handled below.
    }
    if (!response.ok || result.status !== 'success') {
      throw new Error(result.error || `Image upload failed (${response.status})`);
    }
    return result.object_key;
  },

  // Fetch a stored image through the backend and expose it as a local blob URL
  // for use in an <img>. Callers are responsible for revoking the URL.
  async getImageUrl(objectKey) {
    const response = await apiFetch(
      `${API_BASE_URL}/minio-object?object_key=${encodeURIComponent(objectKey)}`,
      { headers: authOnlyHeaders() }
    );
    if (!response.ok) throw new Error('Failed to load image');
    const blob = await response.blob();
    return URL.createObjectURL(blob);
  },

  // Set/Change password
  async setPassword(new_password) {
    const response = await apiFetch(
      `${API_BASE_URL}/password-set?new_password=${encodeURIComponent(new_password)}`,
      {
        method: 'POST',
        headers: authHeaders(),
      }
    );
    return response.json();
  },
};


