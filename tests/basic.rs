use _util::{create_pair, drive_until_channel, event_channel, event_discovery_key, next_event};
use futures_lite::StreamExt;
use hypercore_protocol::{
    Channel, CommandTx, DiscoveryKey, Event, Message, Protocol, discovery_key, schema::*,
};
use std::{io, time::Duration};
use tokio::task;

mod _util;

#[tokio::test]
async fn basic_protocol() -> anyhow::Result<()> {
    let (mut proto_a, mut proto_b) = create_pair();

    let next_a = tokio::task::spawn(async move {
        let e1 = proto_a.next().await;
        let e1 = e1.unwrap();
        _ = tokio::time::timeout(Duration::from_millis(200), proto_a.next()).await;

        (proto_a, e1)
    });

    let next_b = tokio::task::spawn(async move {
        let e1 = proto_b.next().await;
        let e1 = e1.unwrap();
        (proto_b, e1)
    });

    let (proto_a, event_a) = next_a.await?;
    let (proto_b, event_b) = next_b.await?;

    assert!(matches!(event_a, Ok(Event::Handshake(_))));
    assert!(matches!(event_b, Ok(Event::Handshake(_))));

    assert_eq!(proto_a.public_key(), proto_b.remote_public_key().unwrap());
    assert_eq!(proto_b.public_key(), proto_a.remote_public_key().unwrap());

    let key = [3u8; 32];

    proto_a.open(key).await?;

    let next_a = next_event(proto_a);
    let next_b = next_event(proto_b);

    let (proto_b, event_b) = next_b.await?;
    assert!(matches!(event_b, Ok(Event::DiscoveryKey(_))));
    assert_eq!(event_discovery_key(event_b.unwrap()), discovery_key(&key));

    proto_b.open(key).await?;

    let next_b = next_event(proto_b);
    let (proto_b, event_b) = next_b.await?;
    assert!(matches!(event_b, Ok(Event::Channel(_))));
    let mut channel_b = event_channel(event_b.unwrap());

    let (proto_a, event_a) = next_a.await?;
    assert!(matches!(event_a, Ok(Event::Channel(_))));
    let mut channel_a = event_channel(event_a.unwrap());

    assert_eq!(channel_a.discovery_key(), channel_b.discovery_key());

    channel_a.send(want(0, 10)).await?;

    channel_b.send(want(10, 5)).await?;

    let next_a = next_event(proto_a);
    let next_b = next_event(proto_b);

    let channel_event_b = channel_b.next().await;
    assert_eq!(channel_event_b, Some(want(0, 10)));

    let channel_event_a = channel_a.next().await;
    assert_eq!(channel_event_a, Some(want(10, 5)));

    channel_a.close().await?;

    let (_, event_a) = next_a.await?;
    let (_, event_b) = next_b.await?;

    assert!(matches!(event_a, Ok(Event::Close(_))));
    assert!(matches!(event_b, Ok(Event::Close(_))));
    assert!(channel_a.closed());
    assert!(channel_b.closed());
    Ok(())
}

#[tokio::test]
async fn open_close_channels() -> anyhow::Result<()> {
    let (proto_a, proto_b) = create_pair();

    let key1 = [0u8; 32];
    let key2 = [1u8; 32];

    proto_a.open(key1).await?;
    proto_b.open(key1).await?;

    let next_a = drive_until_channel(proto_a);
    let next_b = drive_until_channel(proto_b);

    let (proto_a, channel_a1) = next_a.await??;

    let (proto_b, channel_b1) = next_b.await??;

    proto_a.open(key2).await?;
    proto_b.open(key2).await?;

    let next_a = drive_until_channel(proto_a);
    let next_b = drive_until_channel(proto_b);

    let (proto_a, mut channel_a2) = next_a.await??;
    let (proto_b, mut channel_b2) = next_b.await??;

    eprintln!(
        "got channels: {:?}",
        (&channel_a1, &channel_a2, &channel_b1, &channel_b2)
    );

    let channels_a: Vec<&DiscoveryKey> = proto_a.channels().collect();
    let channels_b: Vec<&DiscoveryKey> = proto_b.channels().collect();
    eprintln!("open channels a {:?}", channels_a.len());
    eprintln!("open channels b {:?}", channels_b.len());
    assert_eq!(channels_a.len(), 2);
    assert_eq!(channels_b.len(), 2);

    channel_a1.close().await?;

    let next_a = next_event(proto_a);
    let next_b = next_event(proto_b);
    let (mut proto_a, ev_a) = next_a.await?;
    let (mut proto_b, ev_b) = next_b.await?;
    let ev_a = ev_a?;
    let ev_b = ev_b?;
    eprintln!("next a: {ev_a:?}");
    eprintln!("next b: {ev_b:?}");

    let channels_a: Vec<&DiscoveryKey> = proto_a.channels().collect();
    let channels_b: Vec<&DiscoveryKey> = proto_b.channels().collect();
    eprintln!("open channels a {:?}", channels_a.len());
    eprintln!("open channels b {:?}", channels_b.len());
    assert_eq!(channels_a.len(), 1);
    assert_eq!(channels_b.len(), 1);

    let res = channel_a1.send(want(0, 1)).await;
    assert!(matches!(res, Err(ref e) if e.kind() == io::ErrorKind::ConnectionAborted));

    let res = channel_b1.send(want(0, 2)).await;
    assert!(matches!(res, Err(ref e) if e.kind() == io::ErrorKind::ConnectionAborted));

    // Test that channel 2 still works
    let res = channel_a2.send(want(0, 10)).await;
    assert!(matches!(res, Ok(())));

    let res = channel_b2.send(want(0, 20)).await;
    assert!(matches!(res, Ok(())));

    // Check that the message arrives.
    task::spawn(async move {
        loop {
            proto_a.next().await.unwrap().unwrap();
        }
    });
    task::spawn(async move {
        loop {
            proto_b.next().await.unwrap().unwrap();
        }
    });

    let msg_a = channel_a2.next().await;
    let msg_b = channel_b2.next().await;

    assert_eq!(msg_a, Some(want(0, 20)));
    assert_eq!(msg_b, Some(want(0, 10)));

    eprintln!("all good!");
    Ok(())
}

fn want(start: u64, length: u64) -> Message {
    Message::Want(Want { start, length })
}

/// Regression test: two `Open` messages queued before the first flush must not get batched
/// into one multi-message write. `Vec<ChannelMessage>`'s multi-message encoding groups
/// messages by channel number to save repeating it, but `Open`/`Close` don't have an outer
/// channel number at all (it's embedded in their own payload, framed via a dedicated 2-byte
/// prefix) — only the single-message path encodes them correctly. Unlike `open_close_channels`
/// above (which fully establishes key1 before ever opening key2, so each `Open` is always
/// flushed alone), this opens both keys back-to-back with no driving in between, so they're
/// still queued together when the first flush happens.
#[tokio::test]
async fn two_opens_queued_before_first_flush() -> anyhow::Result<()> {
    let (proto_a, proto_b) = create_pair();

    let key1 = [4u8; 32];
    let key2 = [5u8; 32];

    proto_a.open(key1).await?;
    proto_a.open(key2).await?;
    proto_b.open(key1).await?;
    proto_b.open(key2).await?;

    let next_a = drive_until_channel(proto_a);
    let next_b = drive_until_channel(proto_b);
    let (proto_a, _channel_a1) = next_a.await??;
    let (proto_b, _channel_b1) = next_b.await??;

    let next_a = drive_until_channel(proto_a);
    let next_b = drive_until_channel(proto_b);
    let (proto_a, _channel_a2) = next_a.await??;
    let (proto_b, _channel_b2) = next_b.await??;

    assert_eq!(proto_a.channels().count(), 2);
    assert_eq!(proto_b.channels().count(), 2);
    Ok(())
}

/// When the other side closes the connection, every channel closes with it, as if the other
/// side had sent `Close`, and the protocol stream ends, as protomux's do, rather than waiting
/// forever for more.
#[tokio::test]
async fn the_other_side_closing_the_connection_ends_the_stream_and_its_channels()
-> anyhow::Result<()> {
    let (proto_a, proto_b) = create_pair();
    let key = [7u8; 32];
    proto_a.open(key).await?;
    proto_b.open(key).await?;
    // Both driven at once: each side's channel needs the other's handshake and open.
    let (driving_a, driving_b) = (drive_until_channel(proto_a), drive_until_channel(proto_b));
    let (proto_a, channel_a) = driving_a.await??;
    let (mut proto_b, mut channel_b) = driving_b.await??;

    drop(channel_a);
    drop(proto_a);

    let rest = tokio::time::timeout(Duration::from_secs(2), async {
        let mut events = Vec::new();
        while let Some(event) = proto_b.next().await {
            events.push(event?);
        }
        Ok::<_, io::Error>(events)
    })
    .await
    .map_err(|_| anyhow::anyhow!("the protocol stream never ended"))??;
    assert!(
        rest.iter()
            .any(|event| matches!(event, Event::Close(dkey) if *dkey == discovery_key(&key))),
        "expected the channel's Close, got {rest:?}"
    );
    // The channel is closed as if the other side had sent `Close`.
    let channel_message = tokio::time::timeout(Duration::from_secs(2), channel_b.next())
        .await
        .map_err(|_| anyhow::anyhow!("the channel never heard it was closed"))?;
    assert!(
        matches!(channel_message, Some(Message::Close(_))),
        "expected Close, got {channel_message:?}"
    );
    assert!(channel_b.closed());
    Ok(())
}

/// Drive `proto` in the background, handing every event to the returned receiver. Open
/// channels through the returned `CommandTx`, since the protocol itself moved into the task.
fn drive_in_background(
    mut proto: Protocol,
) -> (
    CommandTx,
    tokio::sync::mpsc::UnboundedReceiver<Event>,
    task::JoinHandle<io::Result<()>>,
) {
    let commands = proto.commands();
    let (events_tx, events_rx) = tokio::sync::mpsc::unbounded_channel();
    let driving = task::spawn(async move {
        while let Some(event) = proto.next().await {
            let _ = events_tx.send(event?);
        }
        Ok(())
    });
    (commands, events_rx, driving)
}

/// The next channel, skipping the `Handshake` and any `DiscoveryKey` (raised when the other
/// side's `Open` arrives before ours), failing after 2 s.
async fn next_channel(
    events: &mut tokio::sync::mpsc::UnboundedReceiver<Event>,
) -> anyhow::Result<Channel> {
    loop {
        match next_non_handshake_event(events).await? {
            Event::Channel(channel) => return Ok(channel),
            Event::DiscoveryKey(_) => {}
            other => anyhow::bail!("expected a channel, got {other:?}"),
        }
    }
}

/// The next message on `channel`, failing after 2 s.
async fn next_message(channel: &mut Channel) -> anyhow::Result<Option<Message>> {
    tokio::time::timeout(Duration::from_secs(2), channel.next())
        .await
        .map_err(|_| anyhow::anyhow!("no message on the channel within 2 s"))
}

/// The next event that isn't a `Handshake`, failing after 2 s.
async fn next_non_handshake_event(
    events: &mut tokio::sync::mpsc::UnboundedReceiver<Event>,
) -> anyhow::Result<Event> {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .map_err(|_| anyhow::anyhow!("no event within 2 s"))?
            .ok_or_else(|| anyhow::anyhow!("the protocol stream ended"))?;
        if !matches!(event, Event::Handshake(_)) {
            return Ok(event);
        }
    }
}

/// Opening a key that is already open on our side does nothing: one `Open` goes out, so the
/// other side sees one channel. A second `Open` for the key is what a JS peer rejects.
#[tokio::test]
async fn opening_a_key_twice_opens_one_channel() -> anyhow::Result<()> {
    let (proto_a, proto_b) = create_pair();
    let key = [8u8; 32];
    let (commands_a, mut events_a, _driving_a) = drive_in_background(proto_a);
    let (commands_b, mut events_b, _driving_b) = drive_in_background(proto_b);
    commands_a.open(key).await?;
    commands_a.open(key).await?;
    commands_b.open(key).await?;

    let mut channel_a = next_channel(&mut events_a).await?;
    let mut channel_b = next_channel(&mut events_b).await?;

    // Everything A sent before this message, including any second `Open`, reached B first.
    channel_a.send(want(0, 1)).await?;
    assert_eq!(next_message(&mut channel_b).await?, Some(want(0, 1)));
    channel_b.send(want(1, 1)).await?;
    assert_eq!(next_message(&mut channel_a).await?, Some(want(1, 1)));
    let extra_events_b: Vec<Event> = std::iter::from_fn(|| events_b.try_recv().ok()).collect();
    assert!(
        extra_events_b.is_empty(),
        "B should see a single channel, got more events: {extra_events_b:?}"
    );
    Ok(())
}

/// After a channel closes, opening its key again opens a new channel.
#[tokio::test]
async fn a_closed_channel_can_be_opened_again() -> anyhow::Result<()> {
    let (proto_a, proto_b) = create_pair();
    let key = [9u8; 32];
    let (commands_a, mut events_a, _driving_a) = drive_in_background(proto_a);
    let (commands_b, mut events_b, _driving_b) = drive_in_background(proto_b);
    commands_a.open(key).await?;
    commands_b.open(key).await?;
    let channel_a = next_channel(&mut events_a).await?;
    let _channel_b = next_channel(&mut events_b).await?;

    channel_a.close().await?;
    assert!(matches!(
        next_non_handshake_event(&mut events_a).await?,
        Event::Close(_)
    ));
    assert!(matches!(
        next_non_handshake_event(&mut events_b).await?,
        Event::Close(_)
    ));

    commands_a.open(key).await?;
    commands_b.open(key).await?;
    let channel_a = next_channel(&mut events_a).await?;
    let mut channel_b = next_channel(&mut events_b).await?;
    channel_a.send(want(2, 1)).await?;
    assert_eq!(next_message(&mut channel_b).await?, Some(want(2, 1)));
    Ok(())
}

/// When the other side rejects a channel we opened, as JS does for a key it has no core for,
/// only that channel closes: the connection and its other channels carry on.
#[tokio::test]
async fn a_rejected_channel_closes_alone() -> anyhow::Result<()> {
    let (proto_a, proto_b) = create_pair();
    let shared_key = [10u8; 32];
    let rejected_key = [11u8; 32];
    let (commands_a, mut events_a, _driving_a) = drive_in_background(proto_a);
    let (commands_b, mut events_b, _driving_b) = drive_in_background(proto_b);
    commands_a.open(shared_key).await?;
    commands_b.open(shared_key).await?;
    let mut channel_a = next_channel(&mut events_a).await?;
    let channel_b = next_channel(&mut events_b).await?;

    // A's second channel gets local id 2. B has no core for it: it learns the key, then
    // rejects it. Rust never rejects on its own, so B sends the reject through its channel,
    // which puts the same `0x00 0x02 <id>` frame on the wire as JS's protomux.
    commands_a.open(rejected_key).await?;
    assert_eq!(
        event_discovery_key(next_non_handshake_event(&mut events_b).await?),
        discovery_key(&rejected_key)
    );
    channel_b
        .send(Message::Reject(Reject { channel: 2 }))
        .await?;

    match next_non_handshake_event(&mut events_a).await? {
        Event::Close(closed) => assert_eq!(closed, discovery_key(&rejected_key)),
        other => panic!("expected the rejected channel's Close, got {other:?}"),
    }
    channel_b.send(want(3, 1)).await?;
    assert_eq!(next_message(&mut channel_a).await?, Some(want(3, 1)));
    assert!(!channel_a.closed());
    Ok(())
}
