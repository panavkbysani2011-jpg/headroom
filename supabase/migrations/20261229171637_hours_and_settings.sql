-- Two places, kept apart on purpose:
--   hours, events   the log of laptops whose owner said yes. A random number, never a name or an account
--   settings  the settings of people who signed in, to take them along to another laptop
--
-- These rules hold here, not only in the app, because everybody can take the public key out of a program.

-- ---------------------------------------------------------------- the log: one line for each hour of use
create table public.hours (
    -- A random number that Headroom rolls once. It is not made from anything of the laptop.
    person         uuid not null,
    hour           timestamptz not null check (hour = date_trunc('hour', hour, 'UTC')),
    made           date not null default current_date,
    version        text not null check (version ~ '^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}$'),
    windows        integer not null check (windows between 19045 and 99999),
    memory_gb      smallint not null check (memory_gb between 1 and 512),
    threads        smallint not null check (threads between 1 and 512),
    slow_drive     boolean,
    -- Whether automatic help was on, so that hours with and without it can be compared.
    helps          boolean not null,
    minutes        smallint not null check (minutes between 1 and 60),
    -- How it felt.
    stutters       integer not null check (stutters between 0 and 10000),
    still_ms       integer not null check (still_ms between 0 and 3600000),
    from_memory    integer not null check (from_memory between 0 and 10000),
    from_processor integer not null check (from_processor between 0 and 10000),
    from_drive     integer not null check (from_drive between 0 and 10000),
    from_heat      integer not null check (from_heat between 0 and 10000),
    hung           smallint not null check (hung between 0 and 1000),
    crashed        smallint not null check (crashed between 0 and 1000),
    -- How full it was, in percent.
    memory_middle  smallint not null check (memory_middle between 0 and 100),
    memory_most    smallint not null check (memory_most between 0 and 100),
    processor_middle smallint not null check (processor_middle between 0 and 100),
    -- What Headroom did, and whether it helped.
    eased          integer not null check (eased between 0 and 10000),
    acted          integer not null check (acted between 0 and 10000),
    undone         integer not null check (undone between 0 and 10000),
    freed_mb       integer not null check (freed_mb between 0 and 10000000),
    faster         real check (faster between 0.1 and 100),
    -- What Headroom itself costs and what went wrong in it.
    own_mb         smallint not null check (own_mb between 0 and 10000),
    own_processor  real not null check (own_processor between 0 and 100),
    own_errors     smallint not null check (own_errors between 0 and 1000),
    battery_minutes smallint check (battery_minutes between 0 and 60),
    apps_open      smallint check (apps_open between 0 and 1000),
    -- The hour as a line: up to twelve values in percent, one for each five minutes.
    line_memory    smallint[] check (cardinality(line_memory) <= 12 and 0 <= all (line_memory) and 100 >= all (line_memory)),
    line_processor smallint[] check (cardinality(line_processor) <= 12 and 0 <= all (line_processor) and 100 >= all (line_processor)),
    line_drive     smallint[] check (cardinality(line_drive) <= 12 and 0 <= all (line_drive) and 100 >= all (line_drive)),
    primary key (person, hour),
    check (from_memory + from_processor + from_drive + from_heat <= stutters)
);
create index hours_made on public.hours (made);

alter table public.hours enable row level security;
revoke all on public.hours from public, anon, authenticated;
-- The app may add a line and nothing else: not read, not change, not count.
grant insert (person, hour, version, windows, memory_gb, threads, slow_drive, helps, minutes, stutters, still_ms, from_memory,
    from_processor, from_drive, from_heat, hung, crashed, memory_middle, memory_most, processor_middle, eased, acted, undone,
    freed_mb, faster, own_mb, own_processor, own_errors, battery_minutes, apps_open,
    line_memory, line_processor, line_drive) on public.hours to anon;
create policy "the app may add a line" on public.hours for insert to anon with check (true);

-- 100 people with 12 hours each are 1200 lines a day. More than 5000 is somebody who plays with the key.
create function public.not_too_many() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
    if new.hour > now() + interval '1 hour' or new.hour < now() - interval '8 days' then
        raise exception 'not an hour of this week';
    end if;
    if (select count(*) from public.hours where made = current_date) >= 5000 then
        raise exception 'enough for today';
    end if;
    return new;
end $$;
revoke all on function public.not_too_many() from public, anon, authenticated;
create trigger not_too_many before insert on public.hours for each row execute function public.not_too_many();

-- ---------------------------------------------------------------- the log: every single thing that was found or done
-- Only these names can be sent. An app that is not here is sent as "other", so no private program shows up by its name.
create table public.apps (name text primary key, kind text not null);
insert into public.apps values
    ('chrome', 'browser'),
    ('edge', 'browser'),
    ('firefox', 'browser'),
    ('brave', 'browser'),
    ('opera', 'browser'),
    ('vivaldi', 'browser'),
    ('arc', 'browser'),
    ('whatsapp', 'chat'),
    ('discord', 'chat'),
    ('telegram', 'chat'),
    ('signal', 'chat'),
    ('slack', 'chat'),
    ('teams', 'chat'),
    ('zoom', 'chat'),
    ('skype', 'chat'),
    ('messenger', 'chat'),
    ('steam', 'game'),
    ('epic-games', 'game'),
    ('minecraft', 'game'),
    ('roblox', 'game'),
    ('valorant', 'game'),
    ('fortnite', 'game'),
    ('gta', 'game'),
    ('counter-strike', 'game'),
    ('league-of-legends', 'game'),
    ('genshin-impact', 'game'),
    ('riot-client', 'game'),
    ('xbox', 'game'),
    ('ea-app', 'game'),
    ('battle-net', 'game'),
    ('word', 'office'),
    ('excel', 'office'),
    ('powerpoint', 'office'),
    ('outlook', 'office'),
    ('onenote', 'office'),
    ('access', 'office'),
    ('publisher', 'office'),
    ('acrobat', 'office'),
    ('libreoffice', 'office'),
    ('notion', 'office'),
    ('obsidian', 'office'),
    ('notepad', 'office'),
    ('notepad-plus-plus', 'office'),
    ('vscode', 'code'),
    ('visual-studio', 'code'),
    ('intellij', 'code'),
    ('pycharm', 'code'),
    ('android-studio', 'code'),
    ('antigravity', 'code'),
    ('cursor', 'code'),
    ('git', 'code'),
    ('node', 'code'),
    ('python', 'code'),
    ('java', 'code'),
    ('docker', 'code'),
    ('rust-compiler', 'code'),
    ('c-compiler', 'code'),
    ('terminal', 'code'),
    ('unity', 'code'),
    ('unreal', 'code'),
    ('arduino', 'code'),
    ('spotify', 'media'),
    ('vlc', 'media'),
    ('netflix', 'media'),
    ('itunes', 'media'),
    ('photos', 'media'),
    ('obs', 'media'),
    ('audacity', 'media'),
    ('media-player', 'media'),
    ('youtube-music', 'media'),
    ('photoshop', 'picture'),
    ('illustrator', 'picture'),
    ('premiere', 'picture'),
    ('after-effects', 'picture'),
    ('lightroom', 'picture'),
    ('figma', 'picture'),
    ('canva', 'picture'),
    ('blender', 'picture'),
    ('gimp', 'picture'),
    ('inkscape', 'picture'),
    ('davinci-resolve', 'picture'),
    ('capcut', 'picture'),
    ('onedrive', 'files'),
    ('google-drive', 'files'),
    ('dropbox', 'files'),
    ('winrar', 'files'),
    ('seven-zip', 'files'),
    ('qbittorrent', 'files'),
    ('explorer', 'files'),
    ('defender', 'safety'),
    ('mcafee', 'safety'),
    ('norton', 'safety'),
    ('avast', 'safety'),
    ('avg', 'safety'),
    ('kaspersky', 'safety'),
    ('bitdefender', 'safety'),
    ('quick-heal', 'safety'),
    ('malwarebytes', 'safety'),
    ('myasus', 'maker'),
    ('armoury-crate', 'maker'),
    ('g-helper', 'maker'),
    ('hp-support', 'maker'),
    ('lenovo-vantage', 'maker'),
    ('dell-support', 'maker'),
    ('nvidia-app', 'maker'),
    ('amd-software', 'maker'),
    ('intel-graphics', 'maker'),
    ('realtek', 'maker'),
    ('logitech', 'maker'),
    ('razer-synapse', 'maker'),
    ('ccleaner', 'cleaner'),
    ('pc-manager', 'cleaner'),
    ('mem-reduct', 'cleaner'),
    ('process-lasso', 'cleaner'),
    ('argus', 'cleaner'),
    ('windows', 'windows'),
    ('windows-update', 'windows'),
    ('search', 'windows'),
    ('widgets', 'windows'),
    ('phone-link', 'windows'),
    ('store', 'windows'),
    ('edge-webview', 'windows'),
    ('compressed-memory', 'windows'),
    ('task-manager', 'windows'),
    ('settings', 'windows'),
    ('headroom', 'other'),
    ('claude', 'other'),
    ('chatgpt', 'other'),
    ('copilot', 'other'),
    ('other', 'other');
alter table public.apps enable row level security;
revoke all on public.apps from public, anon, authenticated;

create table public.events (
    person        uuid not null,
    at            timestamptz not null,
    -- Counts up if several things happen in the same second.
    n             smallint not null default 0 check (n between 0 and 999),
    made          date not null default current_date,
    version       text not null check (version ~ '^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}$'),
    what          text not null check (what in (
        -- found
        'stutter', 'hung', 'app-crashed', 'windows-crashed', 'power-lost', 'memory-low', 'leak', 'objects', 'promised', 'drivers', 'graphics', 'runaway',
        'grown', 'handles', 'copies', 'filling', 'device', 'charger', 'hot', 'drive-busy', 'drive-full', 'drive-worn', 'slow-start', 'no-internet', 'warned',
        -- done
        'freed', 'calmed', 'paused', 'eased', 'preferred', 'saved', 'closed', 'started-again', 'opened-early', 'slept', 'cleaned', 'startup-off', 'startup-on',
        'windows-setting', 'waited', 'nothing-needed', 'left-alone',
        -- how it ended
        'undone', 'went-on', 'failed',
        -- Headroom itself: opened, a page, a button, a question (never its words), a setting, a mistake of its own
        'opened', 'page', 'button', 'asked', 'setting', 'mistake')),
    app           text references public.apps (name),
    cause         text check (cause in ('memory', 'processor', 'drive', 'heat', 'network', 'windows', 'app', 'unknown')),
    by_itself     boolean,
    helped        boolean,
    -- A page, a button or a setting by its short name, or the line in the program where a mistake happened. No room for sentences.
    place         text check (place ~ '^([a-z][a-z-]{0,29}|[a-z_]{1,30}\.rs:[0-9]{1,5})$'),
    lasted_ms     integer check (lasted_ms between 0 and 86400000),
    parts         smallint check (parts between 0 and 1000),
    -- The same small task before and after, in milliseconds.
    before_ms     real check (before_ms between 0 and 100000),
    after_ms      real check (after_ms between 0 and 100000),
    free_before_mb integer check (free_before_mb between 0 and 600000),
    free_after_mb  integer check (free_after_mb between 0 and 600000),
    -- How full the laptop was at that moment, in percent.
    memory        smallint check (memory between 0 and 100),
    processor     smallint check (processor between 0 and 100),
    drive         smallint check (drive between 0 and 100),
    primary key (person, at, n)
);
create index events_made on public.events (made, person);

alter table public.events enable row level security;
revoke all on public.events from public, anon, authenticated;
grant insert (person, at, n, version, what, app, cause, by_itself, helped, place, lasted_ms, parts, before_ms, after_ms, free_before_mb, free_after_mb,
    memory, processor, drive) on public.events to anon;
create policy "the app may add lines" on public.events for insert to anon with check (true);

-- Looked at once for each package of lines, not for each line.
create function public.events_not_too_many() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
    if exists (select from fresh where at > now() + interval '1 hour' or at < now() - interval '8 days') then
        raise exception 'not of this week';
    end if;
    if (select count(*) from public.events e where e.made = current_date and e.person in (select person from fresh)) > 3000
        or (select count(*) from public.events e where e.made = current_date) > 60000 then
        raise exception 'enough for today';
    end if;
    return null;
end $$;
revoke all on function public.events_not_too_many() from public, anon, authenticated;
create trigger events_not_too_many after insert on public.events referencing new table as fresh
    for each statement execute function public.events_not_too_many();

-- "Delete what I sent". Whoever knows the random number can delete its lines, nobody else.
create function public.forget(who uuid) returns void
language sql security definer set search_path = '' as $$
    delete from public.hours where person = who;
    delete from public.events where person = who;
$$;
revoke all on function public.forget(uuid) from public, authenticated;
grant execute on function public.forget(uuid) to anon;

-- ---------------------------------------------------------------- settings of people who signed in
create table public.settings (
    owner   uuid primary key default auth.uid() references auth.users (id) on delete cascade,
    content text not null check (length(content) <= 100000),
    changed timestamptz not null default now()
);
alter table public.settings enable row level security;
revoke all on public.settings from public, anon, authenticated;
grant select, delete on public.settings to authenticated;
grant insert (content, changed), update (content, changed) on public.settings to authenticated;
create policy "only your own" on public.settings for all to authenticated
    using ((select auth.uid()) = owner) with check ((select auth.uid()) = owner);

-- "Delete my account": the account and the settings with it.
create function public.leave() returns void
language sql security definer set search_path = '' as $$
    delete from auth.users where id = (select auth.uid());
$$;
revoke all on function public.leave() from public, anon;
grant execute on function public.leave() to authenticated;
