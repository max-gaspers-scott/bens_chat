import { useEffect, useState, useCallback, useMemo } from 'react';
import { api } from '../api/api';

function ChatList({ currentUser, onSelectChat, selectedChatId }) {
  const [chats, setChats] = useState([]);
  const [loading, setLoading] = useState(true);
  const [search, setSearch] = useState('');

  const loadChats = useCallback(async () => {
    if (!currentUser || !currentUser.username) {
      setLoading(false);
      return;
    }

    setLoading(true);
    try {
      const result = await api.getUserChats(currentUser.username);
      if (result.status === 'success' && result.payload) {
        setChats(result.payload);
      } else {
        console.error('Failed to load chats:', result.status, result.message || 'Unknown error');
      }
    } catch (err) {
      console.error('Failed to load chats:', err);
    } finally {
      setLoading(false);
    }
  }, [currentUser]);

  useEffect(() => {
    loadChats();
  }, [loadChats]);

  // Expose loadChats to parent via custom event
  useEffect(() => {
    const handleRefresh = () => loadChats();
    window.addEventListener('refreshChats', handleRefresh);
    return () => window.removeEventListener('refreshChats', handleRefresh);
  }, [loadChats]);

  const chatName = (chat) =>
    (chat.content && (chat.content.title || chat.content.text)) || 'Unnamed Chat';

  const filteredChats = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return chats;
    return chats.filter((chat) => chatName(chat).toLowerCase().includes(q));
  }, [chats, search]);

  if (loading) {
    return <div className="chat-list loading">Loading chats...</div>;
  }

  if (chats.length === 0) {
    return <div className="chat-list empty">No chats yet. Create one!</div>;
  }

  return (
    <div className="chat-list">
      <h3>Your Chats</h3>
      <div className="chat-search">
        <input
          type="search"
          placeholder="Search chats..."
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          aria-label="Search chats"
        />
      </div>
      {filteredChats.length === 0 && (
        <div className="chat-search-empty">No chats match "{search.trim()}"</div>
      )}
      <ul>
        {filteredChats.map((chat) => (
          <li
            key={chat.message_id}
            className={selectedChatId === chat.message_id ? 'active' : ''}
            onClick={() => onSelectChat(chat.message_id)}
          >
            {chatName(chat)}
          </li>
        ))}
      </ul>
    </div>
  );
}

export default ChatList;
