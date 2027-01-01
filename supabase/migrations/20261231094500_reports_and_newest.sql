-- What people write to the maker when something is wrong. They press Send for each one.
create table public.reports (
    id        bigint generated always as identity primary key,
    at        timestamptz not null default now(),
    kind      text not null check (kind in ('broken', 'answer', 'idea')),
    words     text not null check (length(words) between 4 and 2000),
    page      text check (page ~ '^[a-z][a-z-]{0,29}$'),
    version   text not null check (version ~ '^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}$'),
    windows   integer check (windows between 0 and 99999),
    memory_gb smallint check (memory_gb between 0 and 1024),
    threads   smallint check (threads between 0 and 1024),
    -- The line in the program where Headroom made its last mistake. No room for sentences.
    mistake   text check (mistake ~ '^[a-z_]{1,30}\.rs:[0-9]{1,5}$'),
    -- Only from people who share numbers. Then "Delete what was sent" deletes the report too.
    person    uuid,
    -- For the maker: ticked when it is repaired.
    done      boolean not null default false
);
create index reports_at on public.reports (at);
create index reports_person on public.reports (person);
alter table public.reports enable row level security;
revoke all on public.reports from public, anon, authenticated;
-- The app may add one and nothing else: not read, not change, not count.
grant insert (kind, words, page, version, windows, memory_gb, threads, mistake, person) on public.reports to anon;
create policy "the app may add a report" on public.reports for insert to anon with check (true);

create function public.reports_not_too_many() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
    if (select count(*) from public.reports where at > now() - interval '1 day') >= 500 then
        raise exception 'enough for today';
    end if;
    return new;
end $$;
revoke all on function public.reports_not_too_many() from public, anon, authenticated;
create trigger reports_not_too_many before insert on public.reports for each row execute function public.reports_not_too_many();

-- Which Headroom is the newest. Everybody may read it, only the maker can write it.
create table public.newest (
    id      bigint generated always as identity primary key,
    version text not null check (version ~ '^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}$'),
    words   text not null default '' check (length(words) <= 200),
    at      timestamptz not null default now()
);
alter table public.newest enable row level security;
revoke all on public.newest from public, anon, authenticated;
grant select (id, version, words) on public.newest to anon;
create policy "everybody may see it" on public.newest for select to anon using (true);

-- "Delete what I sent" takes the reports along.
create or replace function public.forget(who uuid) returns void
language sql security definer set search_path = '' as $$
    delete from public.hours where person = who;
    delete from public.events where person = who;
    delete from public.reports where person = who;
$$;
