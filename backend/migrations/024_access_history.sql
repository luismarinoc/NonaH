-- Where an entry came from. Older rows stay empty: nobody wrote it down then.
ALTER TABLE audit_events ADD COLUMN client_ip text;
ALTER TABLE audit_events ADD COLUMN user_agent text;

CREATE INDEX audit_events_access ON audit_events (actor_user_id, created_at DESC)
    WHERE action = 'auth.login';
CREATE INDEX audit_events_logout ON audit_events (object_id)
    WHERE action = 'auth.logout';
