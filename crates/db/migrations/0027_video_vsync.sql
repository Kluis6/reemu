-- Sincronia vertical da janela do jogo (issue #112). Ver domain::video::VsyncMode.
-- 'auto' (padrão: Mailbox, senão FIFO), 'on' (FIFO) ou 'off' (Immediate se houver).
ALTER TABLE video_config ADD COLUMN vsync TEXT NOT NULL DEFAULT 'auto';
