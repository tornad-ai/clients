//! Bounded transfer scheduling; file events are emitted in order even when files overlap.
use crate::{Error, Event, ModelFile};
use futures_util::{StreamExt, stream};
use tornad_net::{Node, Transfer};

const CONCURRENT_FILES: usize = 4;

pub(crate) async fn download_files(
    node: &Node,
    files: &[ModelFile],
    providers: &[String],
    emit: &mut impl FnMut(Event),
) -> Result<(), Error> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut downloads = stream::iter(files)
        .map(|file| {
            let tx = tx.clone();
            async move {
                let _ = tx.send(Event::Started {
                    name: file.path.clone(),
                    size: file.size,
                });
                let mut high_water = 0;
                node.fetch(file.hash, providers, file.size, |event| {
                    let event = match event {
                        Transfer::Progress(bytes) => {
                            high_water = high_water.max(bytes);
                            Transfer::Progress(high_water)
                        }
                        other => other,
                    };
                    forward(event, &file.path, &mut |event| {
                        let _ = tx.send(event);
                    });
                })
                .await?;
                let _ = tx.send(Event::Finished {
                    name: file.path.clone(),
                });
                Ok::<_, Error>(())
            }
        })
        .buffer_unordered(CONCURRENT_FILES);
    loop {
        tokio::select! {
            biased;
            Some(event) = rx.recv() => emit(event),
            result = downloads.next() => match result {
                Some(result) => result?,
                None => break,
            },
        }
    }
    while let Ok(event) = rx.try_recv() {
        emit(event);
    }
    Ok(())
}
pub(crate) fn forward(event: Transfer, name: &str, emit: &mut impl FnMut(Event)) {
    emit(match event {
        Transfer::Progress(bytes) => Event::Progress {
            name: name.into(),
            bytes,
        },
        Transfer::Cached => Event::Cached { name: name.into() },
    });
}
