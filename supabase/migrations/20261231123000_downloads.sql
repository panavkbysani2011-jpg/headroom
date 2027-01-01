-- How often the program is downloaded from the website. One line for each time, with the moment and nothing about who it was.
create table public.downloads (
    id   bigint generated always as identity primary key,
    at   timestamptz not null default now(),
    -- "started": the button was pressed. "finished": the whole file arrived and was right.
    step text not null check (step in ('started', 'finished'))
);
create index downloads_at on public.downloads (at);
alter table public.downloads enable row level security;
revoke all on public.downloads from public, anon, authenticated;
-- The website may add one and nothing else: not read, not change, not count.
grant insert (step) on public.downloads to anon;
create policy "the website may count one" on public.downloads for insert to anon with check (true);

create function public.downloads_not_too_many() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
    if (select count(*) from public.downloads where at > now() - interval '1 day') >= 5000 then
        raise exception 'enough for today';
    end if;
    return new;
end $$;
revoke all on function public.downloads_not_too_many() from public, anon, authenticated;
create trigger downloads_not_too_many before insert on public.downloads for each row execute function public.downloads_not_too_many();
