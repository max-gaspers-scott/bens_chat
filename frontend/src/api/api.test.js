import { api } from './api';

describe('api auth helpers', () => {
  beforeEach(() => {
    localStorage.clear();
    global.fetch = jest.fn().mockResolvedValue({
      json: jest.fn().mockResolvedValue({ ok: true }),
      text: jest.fn().mockResolvedValue('healthy'),
    });
  });

  afterEach(() => {
    jest.resetAllMocks();
  });

  test('login posts username and password to the auth endpoint', async () => {
    await api.login('alice', 'secret');

    expect(fetch).toHaveBeenCalledWith(
      '/auth/login',
      expect.objectContaining({
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: 'alice', password: 'secret' }),
      }),
    );
  });

  test('signUp maps fields to the backend user schema', async () => {
    await api.signUp({
      username: 'alice',
      email: 'alice@example.com',
      password: 'secret',
      phone_number: '',
    });

    expect(fetch).toHaveBeenCalledWith(
      '/users',
      expect.objectContaining({
        body: JSON.stringify({
          name: 'alice',
          phone_number: null,
          email: 'alice@example.com',
          password_hash: 'secret',
        }),
      }),
    );
  });

  test('createConnect4 starts with an empty board', async () => {
    await api.createConnect4({
      senderName: 'alice',
      chatId: 'chat-1',
      boardName: 'Game',
      opponent: 'bob',
    });

    expect(fetch).toHaveBeenCalledWith(
      '/messages',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({
          sender_name: 'alice',
          parent_id: 'chat-1',
          content: {
            turn: 'Red',
            player1: 'alice',
            player2: 'bob',
            name: 'Game',
            grid: Array.from({ length: 7 }, () => ({ row: [] })),
          },
        }),
      }),
    );
  });

  test('protected requests include bearer token when stored', async () => {
    api.setToken('token-123');

    await api.getMessages('chat-1');

    expect(fetch).toHaveBeenCalledWith(
      '/messages?parent=chat-1',
      expect.objectContaining({
        headers: expect.objectContaining({
          Authorization: 'Bearer token-123',
        }),
      }),
    );
  });

  test('unauthorized response (401) clears token and triggers callback', async () => {
    const unauthorizedCallback = jest.fn();
    api.registerUnauthorizedHandler(unauthorizedCallback);
    api.setToken('expired-token');

    global.fetch = jest.fn().mockResolvedValue({
      status: 401,
      json: jest.fn().mockResolvedValue({ status: 'error', error: 'Invalid bearer token' }),
    });

    await expect(api.getMessages('chat-1')).rejects.toThrow('Unauthorized');

    expect(api.getToken()).toBeNull();
    expect(unauthorizedCallback).toHaveBeenCalled();
  });

  test('uploadImage proxies the file through the backend API', async () => {
    api.setToken('token-abc');
    const file = new File(['image-bytes'], 'photo.PNG', { type: 'image/png' });
    global.fetch = jest.fn().mockResolvedValue({
      ok: true,
      status: 201,
      json: jest.fn().mockResolvedValue({
        status: 'success',
        object_key: 'media/chat-1/uuid.png',
      }),
    });

    const objectKey = await api.uploadImage('chat-1', file);

    expect(objectKey).toBe('media/chat-1/uuid.png');
    expect(fetch).toHaveBeenCalledWith(
      '/minio-upload?chat_id=chat-1&file_extension=PNG',
      expect.objectContaining({
        method: 'POST',
        headers: { Authorization: 'Bearer token-abc' },
        body: file,
      }),
    );
  });

  test('uploadImage surfaces the backend error message', async () => {
    global.fetch = jest.fn().mockResolvedValue({
      ok: false,
      status: 415,
      json: jest.fn().mockResolvedValue({
        status: 'error',
        error: 'Unsupported image type',
      }),
    });

    await expect(
      api.uploadImage('chat-1', new File(['x'], 'anim.svg', { type: 'image/svg+xml' })),
    ).rejects.toThrow('Unsupported image type');
  });

  test('getImageUrl fetches the image with auth and returns a blob URL', async () => {
    api.setToken('token-abc');
    const blob = new Blob(['image-bytes'], { type: 'image/png' });
    global.fetch = jest.fn().mockResolvedValue({
      ok: true,
      status: 200,
      blob: jest.fn().mockResolvedValue(blob),
    });
    const originalCreateObjectURL = URL.createObjectURL;
    URL.createObjectURL = jest.fn().mockReturnValue('blob:image-url');

    try {
      const url = await api.getImageUrl('media/chat-1/uuid.png');

      expect(url).toBe('blob:image-url');
      expect(URL.createObjectURL).toHaveBeenCalledWith(blob);
      expect(fetch).toHaveBeenCalledWith(
        '/minio-object?object_key=media%2Fchat-1%2Fuuid.png',
        expect.objectContaining({
          headers: { Authorization: 'Bearer token-abc' },
        }),
      );
    } finally {
      URL.createObjectURL = originalCreateObjectURL;
    }
  });
});